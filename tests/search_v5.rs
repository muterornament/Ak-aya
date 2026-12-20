use akshaya_search::{
    catalog::Metadata,
    index::{Index, Page},
    memory::MemoryProfile,
};
use std::{
    collections::HashSet,
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

#[test]
fn advanced_operators_and_bounded_pages() -> anyhow::Result<()> {
    let mut idx = Index::open(":memory:")?;
    for i in 0..270 {
        idx.upsert_with_metadata(
            &Page {
                url: format!("https://docs.example.org/guide/{i:03}"),
                title: if i == 0 {
                    "Memory safety".into()
                } else {
                    format!("Systems reference {i}")
                },
                body: format!("Rust guide with memory ownership example {i}"),
                links: vec![],
            },
            &Metadata {
                filetype: "html".into(),
                snippet_allowed: i != 0,
                cache_allowed: i == 1,
                ..Default::default()
            },
        )?;
    }
    idx.upsert(&Page {
        url: "https://elsewhere.example/other".into(),
        title: "Python".into(),
        body: "Python guide for memory and scripts".into(),
        links: vec![],
    })?;
    let p1 = idx.search_page("rust site:example.org", 20, 1, false)?;
    let p2 = idx.search_page("rust site:example.org", 20, 2, false)?;
    assert!(p1.has_next && p1.candidate_cap_reached);
    assert_eq!(p1.window_results, 250);
    let seen: HashSet<_> = p1.results.iter().map(|r| &r.url).collect();
    assert!(p2.results.iter().all(|r| !seen.contains(&r.url)));
    assert!(idx
        .search_page("rust site:example.org", 20, 100, false)?
        .results
        .is_empty());
    assert!(
        idx.search_page("rust site:example.org", 20, 13, false)?
            .results
            .len()
            <= 10
    );
    assert_eq!(
        idx.search(r#"intitle:"Memory safety" inurl:guide rust"#, 10)?
            .len(),
        1
    );
    let no = idx.search(r#"intitle:"Memory safety""#, 10)?.remove(0);
    assert!(no.snippet.is_empty() && !no.preview_available);
    let browse = idx
        .search("site:example.org inurl:guide/001", 10)?
        .remove(0);
    assert!(browse.preview_available && !browse.snippet.is_empty());
    assert!(browse.snippet_parts.iter().all(|p| !p.matched));
    assert!(idx.search("site:example.org -rust", 10)?.is_empty());
    assert_eq!(
        idx.search("rust python +guide match:any", 50)?
            .iter()
            .filter(|h| h.url.contains("elsewhere"))
            .count(),
        1
    );
    assert!(idx
        .search("rust python +guide -python match:any", 50)?
        .iter()
        .all(|h| !h.url.contains("elsewhere")));
    assert_eq!(idx.correction("rsut")?.as_deref(), Some("rust"));
    assert_eq!(idx.correction("urst")?.as_deref(), Some("rust"));
    Ok(())
}

#[test]
fn streaming_import_and_privacy() -> anyhow::Result<()> {
    let path = std::env::temp_dir().join(format!(
        "akshaya-import-{}-{}.jsonl",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    let data = concat!(
        "{\"url\":\"https://example.org/a\",\"title\":\"Akṣaya engine\",\"text\":\"A unique imported guide\",\"allow_snippet\":false,\"allow_preview\":true}\n",
        "{\"url\":\"https://example.org/b\",\"title\":\"Reference\",\"text\":\"A different imported document\",\"allow_preview\":true}\n",
        "{\"url\":\"https://example.org/c\",\"title\":\"Duplicate\",\"text\":\"A different imported document\"}\n");
    fs::write(&path, data)?;
    let mut idx = Index::open_with_profile(":memory:", MemoryProfile::Ultra)?;
    let stats = idx.import_pages(&path, 10)?;
    assert_eq!((stats.processed, stats.indexed, stats.duplicate), (3, 2, 1));
    let a = idx.search("unique", 5)?.remove(0);
    assert!(a.snippet.is_empty() && !a.preview_available);
    assert!(idx.preview(&a.url)?.is_none());
    let b = idx.search("different", 5)?.remove(0);
    assert!(!b.snippet.is_empty() && b.preview_available);
    fs::write(
        &path,
        format!(
            "{{\"url\":\"https://example.org/large\",\"title\":\"Large\",\"text\":\"{}\"}}\n",
            "x".repeat(128 * 1024 + 1)
        ),
    )?;
    assert!(idx.import_pages(&path, 1).is_err());
    assert_eq!(idx.count()?, 2);
    fs::write(&path, format!("{data}not valid JSON\n"))?;
    assert!(idx.import_pages(&path, 10).is_err());
    assert_eq!(idx.count()?, 2);
    fs::remove_file(path)?;
    Ok(())
}
