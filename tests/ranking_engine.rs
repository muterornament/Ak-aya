use akshaya_search::{
    index::{Index, Page},
    ranking,
};
#[test]
fn near_duplicates_expansion_and_quality_evaluation() -> anyhow::Result<()> {
    let mut index = Index::open(":memory:")?;
    let body = (0..400)
        .map(|n| format!("topic{n}"))
        .collect::<Vec<_>>()
        .join(" ");
    for (url, text) in [
        ("https://example.org/a", body.clone()),
        ("https://example.org/b", format!("{body} extra")),
        (
            "https://other.example/car",
            "An automobile engine reference".into(),
        ),
    ] {
        index.upsert(&Page {
            url: url.into(),
            title: "technical reference".into(),
            body: text,
            links: vec![],
        })?;
    }
    assert_eq!(index.search("topic25", 10)?.len(), 1);
    assert_eq!(index.search("topic25 duplicates:show", 10)?.len(), 2);
    assert!(index.search("car", 10)?.is_empty());
    assert_eq!(
        index.search("car expand:on", 10)?[0].url,
        "https://other.example/car"
    );
    assert!(index.search("+car expand:on", 10)?.is_empty());
    assert!(index.search("\"car\" expand:on", 10)?.is_empty());
    let file = std::env::temp_dir().join(format!(
        "akshaya-qrels-{}-{}.jsonl",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::write(
        &file,
        r#"{"query":"automobile","relevant":{"https://other.example/car":3}}"#,
    )?;
    let report = ranking::evaluate(&index, &file, 10)?;
    let _ = std::fs::remove_file(file);
    assert_eq!(report.mean_ndcg, 1.);
    assert_eq!(report.mean_reciprocal_rank, 1.);
    assert_eq!(report.mean_recall, 1.);
    Ok(())
}
