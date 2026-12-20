use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::Path, time::Duration};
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
}

pub struct Index {
    pub(crate) conn: Connection,
}

impl Index {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(3))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;
             PRAGMA cache_size=-8192;
             PRAGMA temp_store=FILE;
             PRAGMA max_page_count=262144;
             CREATE TABLE IF NOT EXISTS pages (
               id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, host TEXT NOT NULL,
               title TEXT NOT NULL, body TEXT NOT NULL, anchors TEXT NOT NULL DEFAULT '',
               hash TEXT NOT NULL, authority REAL NOT NULL DEFAULT 0.0
             );
             CREATE INDEX IF NOT EXISTS pages_hash ON pages(hash);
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
        crate::catalog::schema(&conn)?;
        crate::scheduler::schema(&conn)?;
        crate::ranking::schema(&conn)?;
        crate::vertical::schema(&conn)?;
        Ok(Self { conn })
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
        let url = Url::parse(&page.url)?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            bail!("unsupported page URL");
        }
        let body = page.body.replace(['\u{1}', '\u{2}'], " ");
        let hash = format!("{:x}", Sha256::digest(body.as_bytes()));
        let duplicate = self
            .conn
            .query_row(
                "SELECT id FROM pages WHERE hash=?1 AND url<>?2 LIMIT 1",
                params![hash, page.url],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        if duplicate.is_some() {
            self.remove(&page.url)?;
            return Ok(false);
        }
        let exists = self
            .conn
            .query_row("SELECT id FROM pages WHERE url=?1", [&page.url], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
            .is_some();
        if !exists && self.count()? >= MAX_DOCUMENTS {
            bail!("document budget exhausted");
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO pages(url,host,title,body,hash) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(url) DO UPDATE SET title=excluded.title,body=excluded.body,hash=excluded.hash
             WHERE pages.hash<>excluded.hash OR pages.title<>excluded.title",
            params![page.url, url.host_str(), page.title, body, hash],
        )?;
        let id: i64 = tx.query_row("SELECT id FROM pages WHERE url=?1", [&page.url], |r| {
            r.get(0)
        })?;
        tx.execute(
            "INSERT OR IGNORE INTO page_meta(page_id,indexed_at) VALUES(?1,unixepoch())",
            [id],
        )?;
        crate::ranking::write_fingerprint(&tx, id, &body)?;
        tx.execute("DELETE FROM edges WHERE source=?1", [id])?;
        for (target, anchor) in page.links.iter().take(64) {
            tx.execute(
                "INSERT OR IGNORE INTO edges(source,target,anchor) VALUES(?1,?2,?3)",
                params![id, target, anchor],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// PageRank over the observed graph, not the global web. Redistributes dangling mass.
    pub fn rebuild_signals(&mut self) -> Result<()> {
        let ids = {
            let mut stmt = self.conn.prepare("SELECT id FROM pages ORDER BY id")?;
            let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if ids.is_empty() {
            return Ok(());
        }
        let positions: HashMap<i64, usize> =
            ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let mut graph = vec![Vec::new(); ids.len()];
        {
            let mut stmt = self.conn.prepare("SELECT e.source,p.id FROM edges e JOIN pages p ON p.url=e.target WHERE e.source<>p.id")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows {
                let (source, target) = row?;
                if let (Some(&a), Some(&b)) = (positions.get(&source), positions.get(&target)) {
                    graph[a].push(b);
                }
            }
        }
        let ranks = pagerank(&graph);
        let tx = self.conn.transaction()?;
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
        let q = crate::query::parse(input);
        if q.expression.is_empty() {
            return Ok(Vec::new());
        }
        let count = self.count()?.max(1) as f64;
        let limit = crate::policy::result_limit(limit as u64) as usize;
        let mut stmt=self.conn.prepare(
            "SELECT p.url,p.title,CASE WHEN COALESCE(m.snippet_allowed,1)=1 THEN snippet(search,1,char(1),char(2),' … ',29) ELSE '' END,
             -bm25(search,5.0,1.0,1.5),p.authority,COALESCE(m.indexed_at,0),COALESCE(m.filetype,'html'),p.host,f.bits,f.words
             FROM search JOIN pages p ON search.rowid=p.id LEFT JOIN page_meta m ON m.page_id=p.id LEFT JOIN fingerprints f ON f.page_id=p.id
             WHERE search MATCH ?1 AND (?2 IS NULL OR p.host=?2 OR p.host LIKE '%.'||?2)
             AND (?3 IS NULL OR COALESCE(m.filetype,'html')=?3)
             AND (?4 IS NULL OR m.indexed_at>=unixepoch(?4))
             AND (?5 IS NULL OR m.indexed_at<unixepoch(?5))
             AND (?6 IS NULL OR m.indexed_at>=unixepoch()-?6)
             AND (?7=0 OR m.article=1)
             ORDER BY CASE WHEN ?9=1 THEN COALESCE(m.indexed_at,0) ELSE 0 END DESC,bm25(search,5.0,1.0,1.5),p.url LIMIT ?8")?;
        let rows = stmt.query_map(
            params![
                q.expression,
                q.site,
                q.filetype,
                q.after,
                q.before,
                q.past_seconds,
                articles,
                crate::policy::candidate_window(limit as u64) as i64,
                q.recent
            ],
            |r| {
                let lexical: f64 = r.get(3)?;
                let authority: f64 = r.get(4)?;
                let marked: String = r.get(2)?;
                let parts = snippet_parts(&marked);
                let snippet = parts.iter().map(|p| p.text.as_str()).collect::<String>();
                let bits: Option<i64> = r.get(8)?;
                let words: Option<usize> = r.get(9)?;
                Ok(crate::ranking::Candidate {
                    host: r.get(7)?,
                    fingerprint: bits.zip(words).map(|(b, w)| crate::ranking::Fingerprint {
                        bits: b as u64,
                        words: w,
                    }),
                    hit: Hit {
                        url: r.get(0)?,
                        title: r.get(1)?,
                        snippet,
                        snippet_parts: parts,
                        score: lexical * (1.0 + 0.15 * (authority * count).ln_1p()),
                        authority,
                        indexed_at: r.get(5)?,
                        filetype: r.get(6)?,
                    },
                })
            },
        )?;
        let hits = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(crate::ranking::rerank(
            hits,
            limit,
            q.show_duplicates,
            q.site.is_none() && !q.recent,
            q.recent,
        ))
    }
}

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
