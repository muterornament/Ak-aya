//! Small, bounded sitemap parser. No DTDs, external entity resolver or fetching.
use crate::crawler::normalize;
use anyhow::{bail, Result};
use roxmltree::{Document, ParsingOptions};
use url::Url;

pub const MAX_SITEMAPS: usize = 4;
const MAX_LOCATIONS: usize = 5000;
#[derive(Debug, PartialEq, Eq)]
pub enum Sitemap {
    Pages(Vec<String>),
    Index(Vec<String>),
}
pub fn declared(robots: &str, base: &Url) -> Vec<Url> {
    robots
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            if !key.trim().eq_ignore_ascii_case("sitemap") {
                return None;
            }
            let url = normalize(Url::parse(value.split('#').next()?.trim()).ok()?)?;
            (url.origin() == base.origin()).then_some(url)
        })
        .take(MAX_SITEMAPS)
        .collect()
}
pub fn parse(xml: &str, base: &Url) -> Result<Sitemap> {
    if xml.len() > 1024 * 1024 {
        bail!("sitemap exceeds byte budget");
    }
    let opts = ParsingOptions {
        nodes_limit: 25_000,
        allow_dtd: false,
        ..Default::default()
    };
    let doc = Document::parse_with_options(xml, opts)?;
    let root = doc.root_element();
    let (member, index) = match root.tag_name().name() {
        "urlset" => ("url", false),
        "sitemapindex" => ("sitemap", true),
        _ => bail!("unsupported sitemap root"),
    };
    let mut values = Vec::new();
    for node in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == member)
    {
        if let Some(loc) = node
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "loc")
        {
            if let Some(url) = loc
                .text()
                .and_then(|v| Url::parse(v.trim()).ok())
                .and_then(normalize)
            {
                if url.origin() == base.origin() {
                    values.push(url.to_string());
                }
            }
        }
        if values.len() >= MAX_LOCATIONS {
            break;
        }
    }
    Ok(if index {
        Sitemap::Index(values)
    } else {
        Sitemap::Pages(values)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_sitemaps_and_no_external_entities() {
        let base = Url::parse("https://example.org/").unwrap();
        let xml = r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>https://example.org/a?x=1&amp;y=2</loc></url><url><loc>https://other.example/a</loc></url></urlset>"#;
        assert_eq!(
            parse(xml, &base).unwrap(),
            Sitemap::Pages(vec!["https://example.org/a?x=1&y=2".into()])
        );
        assert!(parse(r#"<!DOCTYPE urlset [<!ENTITY x SYSTEM "file:///etc/passwd">]><urlset><url><loc>&x;</loc></url></urlset>"#,&base).is_err());
        assert_eq!(declared("Sitemap: https://example.org/sitemap.xml\nSitemap: https://other.example/sitemap.xml",&base).len(),1);
    }
}
