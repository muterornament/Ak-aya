//! Backward-compatible, disk-backed crawl metadata and vertical indexes.
use crate::{index::Index, query};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use url::Url;

#[derive(Debug, Clone, Default)]
pub struct Metadata {
    pub filetype: String,
    pub article: bool,
    pub cache_allowed: bool,
    pub snippet_allowed: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub media: Vec<Media>,
}
#[derive(Debug, Clone)]
pub struct Media {
    pub kind: String,
    pub url: String,
    pub label: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}
/// Zero size means unrestricted; aspect uses integer ratios, avoiding rounding.
#[derive(Debug, Clone, Copy, Default)]
pub struct MediaFilter {
    pub min_width: u32,
    pub min_height: u32,
    pub aspect: u8, // 0 any, 1 wide, 2 square-ish, 3 tall
}
#[derive(Debug, Serialize)]
pub struct MediaHit {
    pub url: String,
    pub label: String,
    pub page_url: String,
    pub kind: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}
#[derive(Debug, Serialize)]
pub struct Preview {
    pub url: String,
    pub title: String,
    pub text: String,
    pub indexed_at: i64,
}
#[derive(Debug, Serialize)]
pub struct SiteLink {
    pub url: String,
    pub label: String,
}

pub(crate) fn schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS page_meta (
         page_id INTEGER PRIMARY KEY REFERENCES pages(id) ON DELETE CASCADE,
         filetype TEXT NOT NULL DEFAULT 'html', article INTEGER NOT NULL DEFAULT 0,
         cache_allowed INTEGER NOT NULL DEFAULT 0, snippet_allowed INTEGER NOT NULL DEFAULT 1,
         indexed_at INTEGER NOT NULL DEFAULT 0, etag TEXT, last_modified TEXT);
         CREATE INDEX IF NOT EXISTS page_meta_time ON page_meta(indexed_at);
         CREATE VIRTUAL TABLE IF NOT EXISTS vocabulary USING fts5vocab(search,'row');
         CREATE TABLE IF NOT EXISTS media (
           id INTEGER PRIMARY KEY, page_id INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
           kind TEXT NOT NULL, url TEXT NOT NULL, label TEXT NOT NULL, width INTEGER,height INTEGER,
           UNIQUE(page_id,kind,url));
         CREATE INDEX IF NOT EXISTS media_page ON media(page_id);
         CREATE VIRTUAL TABLE IF NOT EXISTS media_search USING fts5(label,content='media',content_rowid='id',tokenize='unicode61');
         CREATE TRIGGER IF NOT EXISTS media_insert AFTER INSERT ON media BEGIN
           INSERT INTO media_search(rowid,label) VALUES(new.id,new.label);
         END;
         CREATE TRIGGER IF NOT EXISTS media_delete AFTER DELETE ON media BEGIN
           INSERT INTO media_search(media_search,rowid,label) VALUES('delete',old.id,old.label);
         END;"
    )?;
    Ok(())
}
fn http_url(s: &str) -> bool {
    Url::parse(s).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    })
}
pub(crate) fn write_metadata(conn: &Connection, id: i64, meta: &Metadata) -> Result<()> {
    conn.execute("INSERT INTO page_meta(page_id,filetype,article,cache_allowed,snippet_allowed,indexed_at,etag,last_modified)
                VALUES(?1,?2,?3,?4,?5,unixepoch(),?6,?7)
                ON CONFLICT(page_id) DO UPDATE SET filetype=excluded.filetype,article=excluded.article,
                cache_allowed=excluded.cache_allowed,snippet_allowed=excluded.snippet_allowed,indexed_at=excluded.indexed_at,etag=excluded.etag,last_modified=excluded.last_modified",
                params![id,meta.filetype,meta.article,meta.cache_allowed && meta.snippet_allowed,meta.snippet_allowed,meta.etag,meta.last_modified])?;
    conn.execute("DELETE FROM media WHERE page_id=?1", [id])?;
    for item in meta.media.iter().take(32) {
        if !http_url(&item.url) || !matches!(item.kind.as_str(), "image" | "video") {
            continue;
        }
        conn.execute("INSERT OR IGNORE INTO media(page_id,kind,url,label,width,height) VALUES(?1,?2,?3,?4,?5,?6)",
                    params![id,item.kind,item.url,item.label,item.width,item.height])?;
    }
    Ok(())
}
impl Index {
    pub fn update_metadata(&mut self, url: &str, meta: &Metadata) -> Result<()> {
        let tx = self.conn.transaction()?;
        let id = tx
            .query_row("SELECT id FROM pages WHERE url=?1", [url], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?;
        if let Some(id) = id {
            write_metadata(&tx, id, meta)?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn validators(&self, url: &str) -> Result<(Option<String>, Option<String>)> {
        Ok(self.conn.query_row("SELECT m.etag,m.last_modified FROM page_meta m JOIN pages p ON p.id=m.page_id WHERE p.url=?1",[url],
            |r|Ok((r.get(0)?,r.get(1)?))).optional()?.unwrap_or((None,None)))
    }
    pub fn known_links(&self, url: &str) -> Result<Vec<String>> {
        let mut stmt=self.conn.prepare("SELECT e.target FROM edges e JOIN pages p ON p.id=e.source WHERE p.url=?1 ORDER BY e.target LIMIT 64")?;
        let rows = stmt.query_map([url], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    /// Complete the final word, optionally requiring previous words to occur in
    /// the same indexed document. No search history, external service or query log.
    pub fn suggest(&self, input: &str, limit: usize) -> Result<Vec<String>> {
        if input.len() > 256 || input.ends_with(char::is_whitespace) {
            return Ok(vec![]);
        }
        let words: Vec<_> = input.split_whitespace().collect();
        if words.is_empty()
            || words.len() > 6
            || words
                .iter()
                .any(|w| !w.chars().all(char::is_alphanumeric) || w.chars().count() > 64)
        {
            return Ok(vec![]);
        }
        let prefix = words.last().unwrap().to_lowercase();
        if prefix.chars().count() < 2 {
            return Ok(vec![]);
        }
        let upper = format!("{prefix}\u{10ffff}");
        let limit = limit.clamp(1, 20);
        // The vocabulary range and context probes are deliberately bounded.
        // Single-word queries retain frequency-ordered completions.
        let max_candidates = if words.len() == 1 { limit } else { 32 };
        let candidates: Vec<String> = {
            let mut stmt=self.conn.prepare("SELECT term FROM (SELECT term,doc FROM vocabulary WHERE term>=?1 AND term<?2 LIMIT 512) ORDER BY doc DESC,term LIMIT ?3")?;
            let rows =
                stmt.query_map(params![prefix, upper, max_candidates as i64], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        if words.len() == 1 {
            return Ok(candidates);
        }
        let context = words[..words.len() - 1].join(" ");
        let mut stmt = self
            .conn
            .prepare("SELECT 1 FROM search WHERE search MATCH ?1 LIMIT 1")?;
        let mut completed = Vec::new();
        for word in candidates {
            let text = format!("{context} {word}");
            let expression = words[..words.len() - 1]
                .iter()
                .map(|w| format!("\"{w}\""))
                .chain(std::iter::once(format!(
                    "\"{}\"",
                    word.replace('"', "\"\"")
                )))
                .collect::<Vec<_>>()
                .join(" AND ");
            if !expression.is_empty()
                && stmt
                    .query_row([expression], |r| r.get::<_, i32>(0))
                    .optional()?
                    .is_some()
            {
                completed.push(text);
                if completed.len() >= limit {
                    break;
                }
            }
        }
        Ok(completed)
    }
    /// A conservative corpus-based typo suggestion, never silently rewrites a query.
    pub fn correction(&self, input: &str) -> Result<Option<String>> {
        if input.len() > 256 {
            return Ok(None);
        }
        let words: Vec<_> = input.split_whitespace().collect();
        if words.is_empty()
            || words.len() > 6
            || words.iter().any(|w| !w.chars().all(char::is_alphanumeric))
        {
            return Ok(None);
        }
        let mut result = Vec::new();
        let mut changes = 0;
        for w in words {
            if changes < 2 {
                if let Some(fixed) = self.word_correction(w)? {
                    changes += 1;
                    result.push(fixed);
                    continue;
                }
            }
            result.push(w.to_owned());
        }
        Ok((changes > 0).then(|| result.join(" ")))
    }

    fn word_correction(&self, input: &str) -> Result<Option<String>> {
        let word = input.trim().to_lowercase();
        let length = word.chars().count();
        if !(4..=32).contains(&length) || !word.chars().all(char::is_alphanumeric) {
            return Ok(None);
        }
        if self
            .conn
            .query_row("SELECT 1 FROM vocabulary WHERE term=?1", [&word], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
            .is_some()
        {
            return Ok(None);
        }
        let mut prefixes = word.chars().take(2);
        let first = prefixes.next().unwrap();
        let second = prefixes.next().unwrap();
        let max: u8 = if length < 6 { 1 } else { 2 };
        let mut best: Option<(u8, i64, String)> = None;
        let mut stmt = self
            .conn
            .prepare("SELECT term,doc FROM vocabulary WHERE term>=?1 AND term<?2 LIMIT 1000")?;
        for prefix in [Some(first), (second != first).then_some(second)]
            .into_iter()
            .flatten()
        {
            let lower = prefix.to_string();
            let upper = format!("{lower}\u{10ffff}");
            let rows = stmt.query_map(params![lower, upper], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (term, frequency) = row?;
                let Some(distance) = query::typo_distance(&word, &term, max) else {
                    continue;
                };
                if distance == 0 {
                    continue;
                }
                let candidate = (distance, -frequency, term);
                if best.as_ref().is_none_or(|b| &candidate < b) {
                    best = Some(candidate);
                }
            }
        }
        Ok(best.map(|(_, _, s)| s))
    }
    pub fn media_search(&self, input: &str, kind: &str, limit: usize) -> Result<Vec<MediaHit>> {
        self.media_search_filtered(input, kind, limit, MediaFilter::default())
    }
    pub fn media_search_filtered(
        &self,
        input: &str,
        kind: &str,
        limit: usize,
        filter: MediaFilter,
    ) -> Result<Vec<MediaHit>> {
        let q = query::parse(input);
        if q.expression.is_empty() || q.web_only() || !matches!(kind, "image" | "video") {
            return Ok(vec![]);
        }
        let mut stmt=self.conn.prepare("SELECT m.url,m.label,p.url,m.kind,m.width,m.height
            FROM media_search JOIN media m ON m.id=media_search.rowid JOIN pages p ON p.id=m.page_id LEFT JOIN page_meta pm ON pm.page_id=p.id
            WHERE media_search MATCH ?1 AND m.kind=?2 AND (?3 IS NULL OR p.host=?3 OR p.host LIKE '%.'||?3)
            AND (?4 IS NULL OR pm.indexed_at>=unixepoch(?4))
            AND (?5 IS NULL OR pm.indexed_at<unixepoch(?5))
            AND (?6 IS NULL OR pm.indexed_at>=unixepoch()-?6)
            AND (?8 IS NULL OR COALESCE(pm.filetype,'html')=?8)
            AND (?9=0 OR m.width>=?9) AND (?10=0 OR m.height>=?10)
            AND (?11=0 OR (m.width>0 AND m.height>0 AND
                CASE ?11 WHEN 1 THEN m.width*5>m.height*6
                WHEN 2 THEN m.width*5<=m.height*6 AND m.height*5<=m.width*6
                WHEN 3 THEN m.height*5>m.width*6 ELSE 0 END))
            ORDER BY bm25(media_search),m.url LIMIT ?7")?;
        let rows = stmt.query_map(
            params![
                q.expression,
                kind,
                q.site,
                q.after,
                q.before,
                q.past_seconds,
                crate::policy::result_limit(limit as u64) as i64,
                q.filetype,
                filter.min_width,
                filter.min_height,
                filter.aspect
            ],
            |r| {
                Ok(MediaHit {
                    url: r.get(0)?,
                    label: r.get(1)?,
                    page_url: r.get(2)?,
                    kind: r.get(3)?,
                    width: r.get(4)?,
                    height: r.get(5)?,
                })
            },
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn preview(&self, url: &str) -> Result<Option<Preview>> {
        Ok(self.conn.query_row("SELECT p.url,p.title,substr(p.body,1,1000),m.indexed_at FROM pages p JOIN page_meta m ON m.page_id=p.id WHERE p.url=?1 AND m.cache_allowed=1 AND m.snippet_allowed=1",[url],
            |r|Ok(Preview{url:r.get(0)?,title:r.get(1)?,text:r.get(2)?,indexed_at:r.get(3)?})).optional()?)
    }
    pub fn sitelinks(&self, url: &str) -> Result<Vec<SiteLink>> {
        let mut stmt=self.conn.prepare("SELECT t.url,t.title FROM edges e JOIN pages p ON p.id=e.source JOIN pages t ON t.url=e.target WHERE p.url=?1 AND p.host=t.host ORDER BY t.authority DESC,t.url LIMIT 3")?;
        let rows = stmt.query_map([url], |r| {
            Ok(SiteLink {
                url: r.get(0)?,
                label: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
