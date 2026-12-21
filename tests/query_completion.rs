use akshaya_search::index::{Index, Page};

#[test]
fn contextual_completions_and_prefix_queries() -> anyhow::Result<()> {
    let mut idx = Index::open(":memory:")?;
    for (path, text) in [
        ("a", "rust ownership memory safety"),
        ("b", "python memory management"),
        ("c", "rust compiler optimization"),
    ] {
        idx.upsert(&Page {
            url: format!("https://example.org/{path}"),
            title: path.to_owned(),
            body: text.to_owned(),
            links: vec![],
        })?;
    }
    let completions = idx.suggest("rust mem", 10)?;
    assert_eq!(completions, vec!["rust memory"]);
    assert_eq!(idx.suggest("python man", 10)?, vec!["python management"]);
    assert!(idx.suggest("python own", 10)?.is_empty());
    assert!(idx.suggest("site:example.org mem", 10)?.is_empty());
    assert!(idx.suggest("rust ", 10)?.is_empty());
    assert_eq!(idx.search("rust own*", 10)?.len(), 1);
    assert!(idx
        .search("rust -own*", 10)?
        .iter()
        .all(|h| h.url.ends_with("/c")));
    assert!(idx.search("rust after:2025-02-30", 10)?.is_empty());
    assert!(idx
        .search("site:example.org before:2025-02-30", 10)?
        .is_empty());
    Ok(())
}
