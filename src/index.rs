use crate::memory::MemoryProfile;
use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{borrow::Cow, path::Path, time::Duration};
use url::Url;

pub const MAX_DOCUMENTS: usize = 50_000;

#[derive(Debug)]
pub struct Page {
    pub url: String,
    pub title: String,
    pub body: String,
    pub links: Vec<(String, String)>,
}

#[derive(Debug, Serialize)]
pub struct SnippetPart {
    pub text: String,
    pub matched: bool,
}
fn snippet_parts(s: &str) -> Vec<SnippetPart> {
    let mut matched = false;
    let mut part = String::new();
    let mut parts = Vec::new();
    for c in s.chars() {
        if c == '\u{1}' || c == '\u{2}' {
            if !part.is_empty() {
                parts.push(SnippetPart {
                    text: std::mem::take(&mut part),
                    matched,
                });
            }
            matched = c == '\u{1}';
        } else {
            part.push(c);
        }
    }
    if !part.is_empty() {
        parts.push(SnippetPart {
            text: part,
            matched,
        });
    }
    parts
}
#[derive(Debug, Serialize)]
pub struct Hit {
    pub url: String,
    pub title: String,
    pub snippet: String,
    pub snippet_parts: Vec<SnippetPart>,
    pub score: f64,
    pub authority: f64,
    pub indexed_at: i64,
    pub filetype: String,
    pub preview_available: bool,
}

/// A page of results from a bounded, deterministic candidate window.
/// window_results is not an exact corpus-wide match count.
#[derive(Debug, Serialize)]
pub struct SearchPage {
    pub results: Vec<Hit>,
    pub page: usize,
    pub per_page: usize,
    pub window_results: usize,
    pub has_next: bool,
    pub candidate_cap_reached: bool,
}

pub struct Index {
    pub(crate) conn: Connection,
    profile: MemoryProfile,
}

impl Index {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with_profile(path, MemoryProfile::default())
    }

    pub fn memory_profile(&self) -> MemoryProfile {
        self.profile
    }

    pub fn open_with_profile(path: impl AsRef<Path>, profile: MemoryProfile) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(3))?;
        let app_id:i64=conn.query_row("PRAGMA application_id",[],|r|r.get(0))?;
        if app_id != 0 { bail!("not an Akṣaya search database"); }

        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;
             PRAGMA mmap_size=0;
             PRAGMA cache_spill=ON;
             PRAGMA temp_store=FILE;
             PRAGMA max_page_count=262144;
             CREATE TABLE IF NOT EXISTS pages (
               id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, host TEXT NOT NULL,
               title TEXT NOT NULL, body TEXT NOT NULL, anchors TEXT NOT NULL DEFAULT '',
               hash TEXT NOT NULL, authority REAL NOT NULL DEFAULT 0.0
             );
             CREATE INDEX IF NOT EXISTS pages_hash ON pages(hash);
             CREATE INDEX IF NOT EXISTS pages_host ON pages(host);
             CREATE TABLE IF NOT EXISTS edges (
               source INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
               target TEXT NOT NULL, anchor TEXT NOT NULL,
               PRIMARY KEY(source,target)
             );
             CREATE INDEX IF NOT EXISTS edges_target ON edges(target);
             CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(
               title, body, anchors, content='pages', content_rowid='id',
               tokenize='unicode61 remove_diacritics 2'
             );
             CREATE TRIGGER IF NOT EXISTS page_insert AFTER INSERT ON pages BEGIN
               INSERT INTO search(rowid,title,body,anchors) VALUES(new.id,new.title,new.body,new.anchors);
             END;
             CREATE TRIGGER IF NOT EXISTS page_delete AFTER DELETE ON pages BEGIN
               INSERT INTO search(search,rowid,title,body,anchors)
               VALUES('delete',old.id,old.title,old.body,old.anchors);
             END;
             CREATE TRIGGER IF NOT EXISTS page_update AFTER UPDATE OF title,body,anchors ON pages BEGIN
               INSERT INTO search(search,rowid,title,body,anchors)
               VALUES('delete',old.id,old.title,old.body,old.anchors);
               INSERT INTO search(rowid,title,body,anchors) VALUES(new.id,new.title,new.body,new.anchors);
             END;"
        )?;
        conn.pragma_update(None, "cache_size", -profile.cache_kib())?;
        conn.pragma_update(
            Some(rusqlite::DatabaseName::Temp),
            "cache_size",
            -profile.cache_kib(),
        )?;
        conn.set_prepared_statement_cache_capacity(8);
        crate::catalog::schema(&conn)?;
        crate::scheduler::schema(&conn)?;
        crate::ranking::schema(&conn)?;
        crate::vertical::schema(&conn)?;
        crate::reference::schema(&conn)?;
        crate::routes::schema(&conn)?;
        Ok(Self { conn, profile })
    }

    pub fn count(&self) -> Result<usize> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM pages", [], |r| r.get(0))?)
    }

    pub fn remove(&mut self, url: &str) -> Result<()> {
        self.conn.execute("DELETE FROM pages WHERE url=?1", [url])?;
        Ok(())
    }

    pub fn upsert(&mut self, page: &Page) -> Result<bool> {
        self.put_document(page, None)
    }

    /// Store search content and its cache/snippet directives atomically.
    /// A concurrent search can never see a new body with stale visibility metadata.
    pub fn upsert_with_metadata(
        &mut self,
        page: &Page,
        meta: &crate::catalog::Metadata,
    ) -> Result<bool> {
        self.put_document(page, Some(meta))
    }

    fn put_document(
        &mut self,
        page: &Page,
        meta: Option<&crate::catalog::Metadata>,
    ) -> Result<bool> {
        let url = Url::parse(&page.url)?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            bail!("unsupported page URL");
        }
        // Avoid allocating and copying the entire body unless marker cleanup is required.
        let body = if page.body.contains(['\u{1}', '\u{2}']) {
            Cow::Owned(page.body.replace(['\u{1}', '\u{2}'], " "))
        } else {
            Cow::Borrowed(page.body.as_str())
        };
        let hash = format!("{:x}", Sha256::digest(body.as_bytes()));
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let duplicate = tx
            .query_row(
                "SELECT id FROM pages WHERE hash=?1 AND url<>?2 LIMIT 1",
                params![hash, page.url],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        if duplicate.is_some() {
            tx.execute("DELETE FROM pages WHERE url=?1", [&page.url])?;
            tx.commit()?;
            return Ok(false);
        }
        let previous: Option<(i64,String,bool)> = tx.query_row(
            "SELECT p.id,p.hash,f.page_id IS NOT NULL FROM pages p LEFT JOIN fingerprints f ON f.page_id=p.id WHERE p.url=?1",
            [&page.url],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        if previous.is_none()
            && tx.query_row("SELECT count(*) FROM pages", [], |r| r.get::<_, usize>(0))?
                >= MAX_DOCUMENTS
        {
            bail!("document budget exhausted");
        }
        tx.execute("INSERT INTO pages(url,host,title,body,hash) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(url) DO UPDATE SET title=excluded.title,body=excluded.body,hash=excluded.hash
             WHERE pages.hash<>excluded.hash OR pages.title<>excluded.title",
             params![page.url,url.host_str(),page.title,body.as_ref(),hash])?;
        let id: i64 = tx.query_row("SELECT id FROM pages WHERE url=?1", [&page.url], |r| {
            r.get(0)
        })?;
        tx.execute(
            "INSERT OR IGNORE INTO page_meta(page_id,indexed_at) VALUES(?1,unixepoch())",
            [id],
        )?;
        if !previous
            .is_some_and(|(_, old_hash, has_fingerprint)| old_hash == hash && has_fingerprint)
        {
            crate::ranking::write_fingerprint(&tx, id, &body)?;
        }
        tx.execute("DELETE FROM edges WHERE source=?1", [id])?;
        for (target, anchor) in page.links.iter().take(64) {
            tx.execute(
                "INSERT OR IGNORE INTO edges(source,target,anchor) VALUES(?1,?2,?3)",
                params![id, target, anchor],
            )?;
        }
        if let Some(meta) = meta {
            crate::catalog::write_metadata(&tx, id, meta)?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// PageRank over the observed graph, not the global web. Redistributes dangling mass.
    pub fn rebuild_signals(&mut self) -> Result<()> {
        // One transaction gives all iterations a consistent graph. Only IDs, degree,
        // two rank vectors, and a fixed batch of pairs are resident in Rust.
        let tx = self.conn.transaction()?;
        let ids = {
            let mut stmt = tx.prepare("SELECT id FROM pages ORDER BY id")?;
            let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if ids.is_empty() {
            return Ok(());
        }
        let ranks = disk_pagerank(&tx, &ids)?;
        {
            let mut update = tx.prepare("UPDATE pages SET authority=?1 WHERE id=?2")?;
            for (i, id) in ids.iter().enumerate() {
                update.execute(params![ranks[i], id])?;
            }
        }
        // Limit repeated anchor terms and avoid rebuilding the FTS index when unchanged.
        tx.execute_batch(
            "UPDATE pages SET anchors=COALESCE((
                 SELECT group_concat(anchor,' ') FROM (
                   SELECT DISTINCT e.anchor AS anchor FROM edges e
                   WHERE e.target=pages.url AND e.source<>pages.id AND e.anchor<>''
                   ORDER BY e.anchor LIMIT 32
                 )
               ),'')
             WHERE anchors<>COALESCE((
                 SELECT group_concat(anchor,' ') FROM (
                   SELECT DISTINCT e.anchor AS anchor FROM edges e
                   WHERE e.target=pages.url AND e.source<>pages.id AND e.anchor<>''
                   ORDER BY e.anchor LIMIT 32
                 )
               ),'');",
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
        self.search_tab(query, limit, false)
    }
    pub fn search_tab(&self, input: &str, limit: usize, articles: bool) -> Result<Vec<Hit>> {
        let limit = crate::policy::result_limit(limit as u64) as usize;
        let window = crate::policy::candidate_window(limit as u64) as usize;
        Ok(self.retrieve(input, limit, 1, window, articles)?.results)
    }

    /// Stable pagination on an unchanged index. At most 250 compact candidates
    /// are ranked on every page; snippets are generated only for the visible slice.
    pub fn search_page(
        &self,
        input: &str,
        limit: usize,
        page: usize,
        articles: bool,
    ) -> Result<SearchPage> {
        let limit = crate::policy::result_limit(limit as u64) as usize;
        let window = crate::policy::candidate_window(50) as usize;
        self.retrieve(input, limit, page.clamp(1, window), window, articles)
    }
    fn retrieve(
        &self,
        input: &str,
        limit: usize,
        page: usize,
        window: usize,
        articles: bool,
    ) -> Result<SearchPage> {
        let q = crate::query::parse(input);
        let mut result = SearchPage {
            results: Vec::new(),
            page,
            per_page: limit,
            window_results: 0,
            has_next: false,
            candidate_cap_reached: false,
        };
        let browse = q.filter_only();
        if q.expression.is_empty() && !browse {
            return Ok(result);
        }
        // Snapshot both passes so that a concurrent crawler cannot invalidate result IDs.
        let tx = self.conn.unchecked_transaction()?;
        let count: f64 = tx
            .query_row("SELECT count(*) FROM pages", [], |r| r.get::<_, i64>(0))?
            .max(1) as f64;
        // Only trusted constant fragments construct SQL; every user value is bound.
        let from = if browse {
            "pages p"
        } else {
            "search JOIN pages p ON search.rowid=p.id"
        };
        let lexical = if browse {
            "1.0"
        } else {
            "-bm25(search,5.0,1.0,1.5)"
        };
        let predicate = if browse { "?1=''" } else { "search MATCH ?1" };
        let order = if browse {
            "p.authority DESC"
        } else {
            "bm25(search,5.0,1.0,1.5)"
        };
        let sql = format!("SELECT p.id,p.url,p.title,{lexical},p.authority,
             COALESCE(m.indexed_at,0),COALESCE(m.filetype,'html'),p.host,f.bits,f.words,
             COALESCE(m.snippet_allowed,1),COALESCE(m.cache_allowed,0) AND COALESCE(m.snippet_allowed,1)
             FROM {from} LEFT JOIN page_meta m ON m.page_id=p.id LEFT JOIN fingerprints f ON f.page_id=p.id
             WHERE {predicate} AND (?2 IS NULL OR p.host=?2 OR p.host LIKE '%.'||?2)
             AND (?3 IS NULL OR COALESCE(m.filetype,'html')=?3)
             AND (?4 IS NULL OR m.indexed_at>=unixepoch(?4))
             AND (?5 IS NULL OR m.indexed_at<unixepoch(?5))
             AND (?6 IS NULL OR m.indexed_at>=unixepoch()-?6)
             AND (?7=0 OR m.article=1)
             AND (?10 IS NULL OR instr(lower(p.url),?10)>0)
             ORDER BY CASE WHEN ?9=1 THEN COALESCE(m.indexed_at,0) ELSE 0 END DESC,{order},p.url LIMIT ?8");
        let candidates = {
            let mut stmt = tx.prepare(&sql)?;
            let rows = stmt.query_map(
                params![
                    q.expression,
                    q.site,
                    q.filetype,
                    q.after,
                    q.before,
                    q.past_seconds,
                    articles,
                    window as i64,
                    q.recent || browse,
                    q.url_contains
                ],
                |r| {
                    let lexical: f64 = r.get(3)?;
                    let authority: f64 = r.get(4)?;
                    let bits: Option<i64> = r.get(8)?;
                    let words: Option<usize> = r.get(9)?;
                    Ok(crate::ranking::Candidate {
                        id: r.get(0)?,
                        snippet_allowed: r.get(10)?,
                        host: r.get(7)?,
                        fingerprint: bits.zip(words).map(|(b, w)| crate::ranking::Fingerprint {
                            bits: b as u64,
                            words: w,
                        }),
                        hit: Hit {
                            url: r.get(1)?,
                            title: r.get(2)?,
                            snippet: String::new(),
                            snippet_parts: Vec::new(),
                            score: lexical * (1.0 + 0.15 * (authority * count).ln_1p()),
                            authority,
                            indexed_at: r.get(5)?,
                            filetype: r.get(6)?,
                            preview_available: r.get(11)?,
                        },
                    })
                },
            )?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        result.candidate_cap_reached = candidates.len() == window;
        let ordered = crate::ranking::rerank(
            candidates,
            window,
            q.show_duplicates,
            q.site.is_none() && !q.recent && !browse,
            q.recent || browse,
        );
        result.window_results = ordered.len();
        let offset = (page - 1) * limit;
        result.has_next = ordered.len() > offset + limit;
        {
            let mut excerpt = if browse {
                tx.prepare("SELECT substr(body,1,240) FROM pages WHERE id=?1 AND ?2=''")?
            } else {
                tx.prepare("SELECT snippet(search,1,char(1),char(2),' … ',29) FROM search WHERE rowid=?1 AND search MATCH ?2")?
            };
            for mut candidate in ordered.into_iter().skip(offset).take(limit) {
                if candidate.snippet_allowed {
                    let marked: String =
                        excerpt.query_row(params![candidate.id, q.expression], |r| r.get(0))?;
                    // Honor nosnippet and cap giant individual tokens in extracted text.
                    let marked: String = marked.chars().take(800).collect();
                    let parts = snippet_parts(&marked);
                    candidate.hit.snippet = parts.iter().map(|p| p.text.as_str()).collect();
                    candidate.hit.snippet_parts = parts;
                }
                result.results.push(candidate.hit);
            }
        }
        tx.commit()?;
        Ok(result)
    }
}

/// Stream edges directly from SQLite, not an O(E) heap adjacency list.
/// At the 50,000-document cap the four arrays use around 1.34 MiB,
/// plus the fixed 8 KiB batch and SQLite working memory.
fn disk_pagerank(conn: &Connection, ids: &[i64]) -> Result<Vec<f64>> {
    let n = ids.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    anyhow::ensure!(n <= MAX_DOCUMENTS, "link graph exceeds document budget");
    let mut degrees = vec![0u32; n];
    let mut counts = conn.prepare("SELECT e.source, count(*) FROM edges e JOIN pages p ON p.url=e.target WHERE e.source<>p.id GROUP BY e.source")?;
    let mut rows = counts.query([])?;
    while let Some(row) = rows.next()? {
        let source: i64 = row.get(0)?;
        let i = ids
            .binary_search(&source)
            .map_err(|_| anyhow::anyhow!("missing source"))?;
        degrees[i] = row.get(1)?;
    }
    drop(rows);
    drop(counts);
    let mut ranks = vec![1.0 / n as f64; n];
    let mut next = vec![0.0; n];
    let mut pairs = [[0u32; 2]; 1024];
    let mut edges = conn.prepare("SELECT e.source,p.id FROM edges e JOIN pages p ON p.url=e.target WHERE e.source<>p.id ORDER BY e.source,e.target")?;
    for _ in 0..30 {
        let dangling: f64 = degrees
            .iter()
            .zip(&ranks)
            .filter(|(d, _)| **d == 0)
            .map(|(_, r)| *r)
            .sum();
        next.fill((0.15 + 0.85 * dangling) / n as f64);
        let mut rows = edges.query([])?;
        let mut used = 0;
        let mut cached_source = None;
        while let Some(row) = rows.next()? {
            let source: i64 = row.get(0)?;
            let target: i64 = row.get(1)?;
            let from = match cached_source {
                Some((id, pos)) if id == source => pos,
                _ => {
                    let pos = ids
                        .binary_search(&source)
                        .map_err(|_| anyhow::anyhow!("missing source"))?
                        as u32;
                    cached_source = Some((source, pos));
                    pos
                }
            };
            let to = ids
                .binary_search(&target)
                .map_err(|_| anyhow::anyhow!("missing target"))? as u32;
            pairs[used] = [from, to];
            used += 1;
            if used == pairs.len() {
                crate::native::rank_accumulate(&pairs, &ranks, &degrees, &mut next)?;
                used = 0;
            }
        }
        crate::native::rank_accumulate(&pairs[..used], &ranks, &degrees, &mut next)?;
        let change: f64 = next.iter().zip(&ranks).map(|(a, b)| (a - b).abs()).sum();
        std::mem::swap(&mut ranks, &mut next);
        if change < 1e-8 {
            break;
        }
    }
    Ok(ranks)
}

// Reference implementation retained for callers and parity tests.
pub fn pagerank(graph: &[Vec<usize>]) -> Vec<f64> {
    let n = graph.len();
    if n == 0 {
        return Vec::new();
    }
    let f = n as f64;
    let mut ranks = vec![1.0 / f; n];
    for _ in 0..30 {
        let dangling: f64 = graph
            .iter()
            .zip(&ranks)
            .filter(|(e, _)| e.is_empty())
            .map(|(_, r)| *r)
            .sum();
        let mut next = vec![(0.15 + 0.85 * dangling) / f; n];
        for (source, edges) in graph.iter().enumerate() {
            if !edges.is_empty() {
                let contribution = 0.85 * ranks[source] / edges.len() as f64;
                for &target in edges {
                    next[target] += contribution;
                }
            }
        }
        let change: f64 = next.iter().zip(&ranks).map(|(a, b)| (a - b).abs()).sum();
        ranks = next;
        if change < 1e-8 {
            break;
        }
    }
    ranks
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_profiles_and_disk_rank_match_reference() -> Result<()> {
        for profile in [
            MemoryProfile::Ultra,
            MemoryProfile::Low,
            MemoryProfile::Balanced,
        ] {
            let idx = Index::open_with_profile(":memory:", profile)?;
            let cache: i64 = idx
                .conn
                .pragma_query_value(None, "cache_size", |r| r.get(0))?;
            assert_eq!(cache, -profile.cache_kib());
            assert_eq!(idx.memory_profile(), profile);
        }
        let mut idx = Index::open(":memory:")?;
        let n = 70;
        let mut graph = vec![vec![]; n];
        for i in 0..n {
            graph[i] = if i == n - 1 {
                vec![]
            } else {
                (0..n).filter(|&j| j != i && j % 3 != i % 3).collect()
            };
            idx.upsert(&Page {
                url: format!("https://example.org/{i}"),
                title: format!("page {i}"),
                body: format!("unique test page {i}"),
                links: graph[i]
                    .iter()
                    .map(|j| (format!("https://example.org/{j}"), "link".into()))
                    .collect(),
            })?;
        }
        idx.rebuild_signals()?;
        let expected = pagerank(&graph);
        let mut stmt = idx
            .conn
            .prepare("SELECT authority FROM pages ORDER BY id")?;
        let actual = stmt
            .query_map([], |r| r.get::<_, f64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        assert_eq!(actual.len(), expected.len());
        for (a, b) in actual.iter().zip(&expected) {
            assert!((a - b).abs() < 1e-10);
        }
        assert!((actual.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        Ok(())
    }
    #[test]
    fn metadata_failure_rolls_back_document_write() -> Result<()> {
        let mut idx = Index::open(":memory:")?;
        let mut page = Page {
            url: "https://example.org/a".into(),
            title: "old".into(),
            body: "original document".into(),
            links: vec![],
        };
        idx.upsert_with_metadata(
            &page,
            &crate::catalog::Metadata {
                snippet_allowed: true,
                ..Default::default()
            },
        )?;
        idx.conn.execute_batch("CREATE TRIGGER fail_meta BEFORE UPDATE ON page_meta BEGIN SELECT RAISE(ABORT,'test rollback'); END;")?;
        page.body = "changed document".into();
        assert!(idx
            .upsert_with_metadata(&page, &crate::catalog::Metadata::default())
            .is_err());
        assert!(idx.search("changed", 10)?.is_empty());
        assert_eq!(idx.search("original", 10)?.len(), 1);
        Ok(())
    }
    #[test]
    fn rank_preserves_probability_and_rewards_links() {
        let r = pagerank(&[vec![2], vec![2], vec![]]);
        assert!((r.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        assert!(r[2] > r[0]);
    }
    #[test]
    fn index_updates_dedup_and_searches_anchors() -> Result<()> {
        let mut idx = Index::open(":memory:")?;
        let mut a = Page {
            url: "https://a.example/".into(),
            title: "Rust ownership".into(),
            body: "Memory safety ownership".into(),
            links: vec![("https://a.example/b".into(), "Systems programming".into())],
        };
        let b = Page {
            url: "https://a.example/b".into(),
            title: "Reference".into(),
            body: "Language handbook".into(),
            links: vec![],
        };
        idx.upsert(&a)?;
        idx.upsert(&b)?;
        idx.rebuild_signals()?;
        assert_eq!(idx.search("systems programming", 10)?[0].url, b.url);
        assert!(idx.search("ownership site:a.example", 10)?.len() == 1);
        assert!(idx.search("ownership site:no.example", 10)?.is_empty());
        a.body = "Concurrent applications".into();
        a.title = "Concurrent".into();
        idx.upsert(&a)?;
        assert!(idx.search("ownership", 10)?.is_empty());
        assert_eq!(idx.search("concurrent", 10)?.len(), 1);
        a.url = "https://a.example/duplicate".into();
        assert!(!idx.upsert(&a)?);
        assert_eq!(idx.count()?, 2);
        idx.remove(&b.url)?;
        assert!(idx.search("handbook", 10)?.is_empty());
        assert!(idx.search("\" OR *", 10)?.is_empty());
        Ok(())
    }
}
