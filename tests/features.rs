use akshaya_search::{
    catalog::{Media, Metadata},
    index::{Index, Page},
};
#[test]
fn operators_vocabulary_metadata_and_media() -> anyhow::Result<()> {
    let mut index = Index::open(":memory:")?;
    let a = Page {
        url: "https://docs.example.net/rust".into(),
        title: "Rust memory guide".into(),
        body: "Rust memory safety and ownership. Learn borrowing.".into(),
        links: vec![],
    };
    let b = Page {
        url: "https://example.net/java".into(),
        title: "Java guide".into(),
        body: "Memory allocation safety Java virtual machine".into(),
        links: vec![],
    };
    index.upsert(&a)?;
    index.upsert(&b)?;
    index.update_metadata(
        &a.url,
        &Metadata {
            filetype: "html".into(),
            article: true,
            cache_allowed: true,
            snippet_allowed: true,
            etag: Some("\"v1\"".into()),
            media: vec![
                Media {
                    kind: "image".into(),
                    url: "https://docs.example.net/diagram.png".into(),
                    label: "Rust ownership diagram".into(),
                    width: Some(640),
                    height: Some(480),
                },
                Media {
                    kind: "video".into(),
                    url: "https://docs.example.net/guide.mp4".into(),
                    label: "Rust ownership tutorial".into(),
                    width: None,
                    height: None,
                },
            ],
            ..Default::default()
        },
    )?;
    index.update_metadata(
        &b.url,
        &Metadata {
            filetype: "txt".into(),
            snippet_allowed: false,
            ..Default::default()
        },
    )?;
    assert_eq!(index.search("\"memory safety\"", 10)?.len(), 1);
    assert_eq!(index.search("memory -java", 10)?[0].url, a.url);
    assert_eq!(
        index
            .search("+rust site:example.net filetype:html past:day", 10)?
            .len(),
        1
    );
    assert_eq!(index.search("memory filetype:txt", 10)?[0].url, b.url);
    assert!(index.search("memory before:2000-01-01", 10)?.is_empty());
    assert!(index.search("memory after:2099-01-01", 10)?.is_empty());
    let h = index.search("ownership", 10)?.remove(0);
    assert!(h.snippet_parts.iter().any(|p| p.matched));
    assert!(index.search("java", 10)?[0].snippet.is_empty());
    assert_eq!(index.search_tab("memory", 10, true)?.len(), 1);
    assert!(index.suggest("ow", 10)?.contains(&"ownership".to_owned()));
    assert_eq!(index.correction("ownershp")?.as_deref(), Some("ownership"));
    assert_eq!(index.media_search("rust", "image", 10)?[0].width, Some(640));
    assert_eq!(index.media_search("rust", "video", 10)?.len(), 1);
    assert!(index
        .media_search("rust before:2000-01-01", "image", 10)?
        .is_empty());
    assert!(index.preview(&a.url)?.is_some());
    assert!(index.preview(&b.url)?.is_none());
    assert_eq!(index.validators(&a.url)?.0.as_deref(), Some("\"v1\""));
    index.remove(&a.url)?;
    assert!(index.media_search("rust", "image", 10)?.is_empty());
    assert!(index.preview(&a.url)?.is_none());
    Ok(())
}
