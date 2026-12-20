//! Streaming import of operator-owned or licensed document feeds; no URL fetching.
use crate::{
    catalog::Metadata,
    index::{Index, Page},
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};
use url::Url;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    url: String,
    title: String,
    text: String,
    #[serde(default)]
    links: Vec<(String, String)>,
    #[serde(default)]
    article: bool,
    #[serde(default)]
    allow_preview: bool,
    #[serde(default = "yes")]
    allow_snippet: bool,
}
fn yes() -> bool {
    true
}

#[derive(Debug, Serialize, Default)]
pub struct ImportStats {
    pub processed: usize,
    pub indexed: usize,
    pub duplicate: usize,
}
fn url_ok(s: &str) -> bool {
    s.len() <= 2048
        && Url::parse(s).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
                && u.fragment().is_none()
        })
}
impl Index {
    /// One bounded JSON record at a time, one atomic transaction per record.
    /// Earlier records remain committed if a malformed/oversized record is encountered.
    pub fn import_pages(&mut self, path: impl AsRef<Path>, limit: usize) -> Result<ImportStats> {
        let mut reader = BufReader::with_capacity(8192, File::open(path)?);
        let budget = self.memory_profile().document_bytes();
        let line_limit = budget * 6 + 512 * 1024; // allows escaped Unicode and 64 bounded links
        let limit = limit.clamp(1, 10_000);
        let mut stats = ImportStats::default();
        let mut line = Vec::new();
        for line_number in 1..=limit {
            line.clear();
            let n = reader
                .by_ref()
                .take((line_limit + 1) as u64)
                .read_until(b'\n', &mut line)?;
            if n == 0 {
                break;
            }
            ensure!(
                n <= line_limit,
                "line {line_number} exceeds serialized record budget ({} already committed)",
                stats.processed
            );
            let d: Document = serde_json::from_slice(&line).with_context(|| {
                format!(
                    "invalid JSON at line {line_number}; {} prior records processed",
                    stats.processed
                )
            })?;
            ensure!(url_ok(&d.url) && !d.title.trim().is_empty() && d.title.len()<=512 &&
                !d.text.trim().is_empty() && d.text.len()<=budget && d.links.len()<=64 &&
                d.links.iter().all(|(url,anchor)|url_ok(url)&&anchor.len()<=256),
                "line {line_number}: invalid URL, title, body or links ({} prior records processed)",stats.processed);
            let page = Page {
                url: d.url,
                title: d.title,
                body: d.text,
                links: d.links,
            };
            let meta = Metadata {
                filetype: "txt".into(),
                article: d.article,
                cache_allowed: d.allow_preview && d.allow_snippet,
                snippet_allowed: d.allow_snippet,
                ..Default::default()
            };
            let added = self.upsert_with_metadata(&page, &meta)?;
            stats.processed += 1;
            if added {
                stats.indexed += 1;
            } else {
                stats.duplicate += 1;
            }
        }
        Ok(stats)
    }
}
