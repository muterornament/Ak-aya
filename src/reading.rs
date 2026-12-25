//! Private, immutable text snapshots. This module does not fetch URLs.
use crate::{query, workspace::{now, Workspace}};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;

const PAGE: usize = 12;
const MAX_ITEMS: usize = 2_000;
const MAX_TEXT: usize = 64 * 1024;

pub(crate) fn schema(conn: &Connection) -> Result<()> {
    conn.execute_batch("
        CREATE TABLE IF NOT EXISTS reading_items(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source TEXT NOT NULL, host TEXT NOT NULL,
            title TEXT NOT NULL, body TEXT NOT NULL,
            clipped INTEGER NOT NULL CHECK(clipped IN (0,1)),
            saved_at INTEGER NOT NULL,
            starred INTEGER NOT NULL DEFAULT 0 CHECK(starred IN (0,1)),
            finished INTEGER NOT NULL DEFAULT 0 CHECK(finished IN (0,1)),
            revision INTEGER NOT NULL DEFAULT 1 CHECK(revision > 0)
        );
        CREATE INDEX IF NOT EXISTS reading_by_host ON reading_items(host);
        CREATE INDEX IF NOT EXISTS reading_recent ON reading_items(saved_at DESC,id DESC);
        CREATE VIRTUAL TABLE IF NOT EXISTS reading_fts USING fts5(
            title,body,host,content='reading_items',content_rowid='id',tokenize='unicode61'
        );
        CREATE TRIGGER IF NOT EXISTS reading_insert AFTER INSERT ON reading_items BEGIN
            INSERT INTO reading_fts(rowid,title,body,host) VALUES(new.id,new.title,new.body,new.host);
        END;
        CREATE TRIGGER IF NOT EXISTS reading_delete AFTER DELETE ON reading_items BEGIN
            INSERT INTO reading_fts(reading_fts,rowid,title,body,host)
                VALUES('delete',old.id,old.title,old.body,old.host);
        END;
        CREATE TRIGGER IF NOT EXISTS reading_immutable
            BEFORE UPDATE OF id,title,body,host,source,clipped,saved_at ON reading_items BEGIN
            SELECT RAISE(ABORT, 'Snapshot content is immutable');
        END;
    ")?;
    Ok(())
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Filter { #[default] All, Starred, Unread }

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Command {
    Save {
        source: String, title: String, body: String,
        #[serde(default)] clipped: bool,
    },
    List {
        #[serde(default)] query: String,
        #[serde(default)] filter: Filter,
        #[serde(default)] offset: usize,
    },
    Open { id: i64 },
    Mark { id: i64, revision: i64, starred: bool, finished: bool },
    Remove { id: i64, revision: i64 },
}

fn source(input: &str) -> Result<(String, String)> {
    ensure!(input.len() <= 4096 && !input.chars().any(char::is_control), "Invalid source URL.");
    let mut url = Url::parse(input).context("Invalid source URL.")?;
    ensure!(matches!(url.scheme(), "https" | "http") && url.username().is_empty()
        && url.password().is_none(), "Use an HTTP(S) URL without credentials.");
    url.set_fragment(None);
    url.set_query(None);
    ensure!(url.as_str().len() <= 4096, "Source URL too long.");
    let host = url.host_str().context("Missing source host.")?.trim_end_matches('.').to_owned();
    ensure!(!host.is_empty(), "Missing source host.");
    Ok((url.to_string(), host))
}

fn save(w: &mut Workspace, input: &str, title: &str, body: &str, clipped: bool) -> Result<Value> {
    let (url, host) = source(input)?;
    ensure!(!title.trim().is_empty() && title.len() <= 512 && !title.chars().any(char::is_control),
        "Use a one-line title of at most 512 bytes.");
    ensure!(!body.trim().is_empty() && body.len() <= MAX_TEXT && !body.contains('\0'),
        "The snapshot must contain 1 to 65536 bytes of text.");
    let tx = w.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // The same path can serve different articles. Never replace a changed text snapshot.
    let existing: Option<i64> = tx.query_row(
        "SELECT id FROM reading_items WHERE host=?1 AND source=?2 AND title=?3 AND body=?4 AND clipped=?5 LIMIT 1",
        params![host, url, title, body, clipped], |r| r.get(0),
    ).optional()?;
    let id = if let Some(id) = existing {
        id
    } else {
        let count: usize = tx.query_row("SELECT count(*) FROM reading_items", [], |r| r.get(0))?;
        ensure!(count < MAX_ITEMS, "Reading list full. Remove a saved item to make room.");
        tx.execute("INSERT INTO reading_items(source,host,title,body,clipped,saved_at)
                    VALUES(?1,?2,?3,?4,?5,?6)", params![url,host,title,body,clipped,now()?])?;
        tx.last_insert_rowid()
    };
    let mut item = open(&tx, id)?;
    item["duplicate"] = json!(existing.is_some());
    tx.commit()?;
    Ok(item)
}

fn open(conn: &Connection, id: i64) -> Result<Value> {
    Ok(conn.query_row(
        "SELECT id,source,title,body,clipped,saved_at,starred,finished,revision
         FROM reading_items WHERE id=?1", [id], |r| Ok(json!({
            "id":r.get::<_,i64>(0)?, "source":r.get::<_,String>(1)?,
            "title":r.get::<_,String>(2)?, "body":r.get::<_,String>(3)?,
            "clipped":r.get::<_,bool>(4)?, "saved_at":r.get::<_,i64>(5)?,
            "starred":r.get::<_,bool>(6)?, "finished":r.get::<_,bool>(7)?,
            "revision":r.get::<_,i64>(8)?
        })),
    ).optional()?.context("Saved page no longer exists.")?)
}

fn list(conn: &Connection, input: &str, filter: Filter, offset: usize) -> Result<Value> {
    ensure!(offset <= MAX_ITEMS, "Invalid reading list offset.");
    ensure!(input.chars().count() <= 512 && !input.contains('\0'), "Search supports 512 characters.");
    let q = query::parse(input.trim());
    ensure!(q.filetype.is_none(), "Reader stores text only. Remove filetype: from your query.");
    let fulltext = !q.expression.is_empty();
    ensure!(input.trim().is_empty() || fulltext || q.filter_only(),
        "Enter a search word, a quoted phrase, or a site or date filter.");
    let cutoff = q.past_seconds.map(|seconds| now().map(|t| t - seconds)).transpose()?;
    let (join, condition, excerpt, order) = if fulltext {
        ("JOIN reading_fts ON reading_fts.rowid=r.id", "reading_fts MATCH ?1",
         "substr(snippet(reading_fts,1,'','','…',18),1,180)",
         if q.recent { "" } else { "bm25(reading_fts, 6.0, 1.0, 2.0)," })
    } else {
        ("", "?1=''", "substr(r.body,1,180)", "")
    };
    // Only fixed SQL fragments above enter the statement. All user input is bound.
    let sql = format!(
        "SELECT r.id,r.title,r.host,r.starred,r.finished,{excerpt}
         FROM reading_items r {join} WHERE {condition}
           AND (?2 IS NULL OR r.host=?2 OR r.host LIKE '%.' || ?2)
           AND (?3 IS NULL OR instr(lower(r.source),?3)>0)
           AND (?4 IS NULL OR r.saved_at >= unixepoch(?4))
           AND (?5 IS NULL OR r.saved_at < unixepoch(?5))
           AND (?6 IS NULL OR r.saved_at >= ?6)
           AND (?7=0 OR r.starred=1) AND (?8=0 OR r.finished=0)
         ORDER BY {order} r.saved_at DESC,r.id DESC LIMIT ?9 OFFSET ?10"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![
        q.expression, q.site, q.url_contains, q.after, q.before, cutoff,
        matches!(filter, Filter::Starred), matches!(filter, Filter::Unread), PAGE+1, offset,
    ], |r| Ok(json!({
        "id":r.get::<_,i64>(0)?, "title":r.get::<_,String>(1)?, "host":r.get::<_,String>(2)?,
        "starred":r.get::<_,bool>(3)?, "finished":r.get::<_,bool>(4)?,
        "snippet":r.get::<_,String>(5)?.split_whitespace().collect::<Vec<_>>().join(" ")
    })))?;
    let mut items = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let more = items.len() > PAGE;
    items.truncate(PAGE);
    Ok(json!({"items":items, "more":more, "offset":offset}))
}

pub(crate) fn run(w: &mut Workspace, command: Command) -> Result<Value> {
    match command {
        Command::Save { source, title, body, clipped } => save(w, &source, &title, &body, clipped),
        Command::List { query, filter, offset } => list(&w.conn, &query, filter, offset),
        Command::Open { id } => open(&w.conn, id),
        Command::Mark { id, revision, starred, finished } => {
            let next = revision.checked_add(1).context("Invalid reading revision.")?;
            ensure!(w.conn.execute(
                "UPDATE reading_items SET starred=?3,finished=?4,revision=?5 WHERE id=?1 AND revision=?2",
                params![id, revision, starred, finished, next])? == 1,
                "This page changed elsewhere. Refresh the list and reopen it.");
            Ok(json!({"id":id,"revision":next,"starred":starred,"finished":finished}))
        }
        Command::Remove { id, revision } => {
            ensure!(w.conn.execute("DELETE FROM reading_items WHERE id=?1 AND revision=?2",
                params![id,revision])? == 1, "This page changed elsewhere. Refresh the list and reopen it.");
            Ok(json!({"removed":id}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bound_and_validate_snapshots() -> Result<()> {
        let mut w = Workspace::init(Connection::open_in_memory()?)?;
        for bad in ["file:///tmp/test", "javascript:alert(1)", "https://user:p@example.org/",
                    "https://examp\nle.org", "data:text/plain,body"] {
            assert!(save(&mut w, bad, "Title", "Text", false).is_err());
        }
        let url = "https://example.org/path?token=private#hash";
        assert!(save(&mut w, url, "Title", " ", false).is_err());
        assert!(save(&mut w, url, "Title", &"x".repeat(MAX_TEXT+1), false).is_err());
        let item = save(&mut w, url, "Title", &"x".repeat(MAX_TEXT), true)?;
        assert_eq!(item["source"], "https://example.org/path");
        assert_eq!(item["clipped"], true);
        assert!(!list(&w.conn,"",Filter::All,0)?.to_string().contains("private"));
        assert!(list(&w.conn,"",Filter::All,MAX_ITEMS+1).is_err());
        assert!(list(&w.conn,&"a".repeat(513),Filter::All,0).is_err());
        Ok(())
    }

    #[test]
    fn query_and_page_without_body_materialization() -> Result<()> {
        let mut w = Workspace::init(Connection::open_in_memory()?)?;
        for i in 0..=PAGE {
            save(&mut w, "https://docs.example.org/reading", &format!("Lesson {i}"),
                 "Rust ownership and memory safety. வணக்கம்", false)?;
        }
        save(&mut w, "https://badexample.org", "Unrelated", "Rust memory safety", false)?;
        let search = |q: &str, offset| list(&w.conn,q,Filter::All,offset);
        let first = search("site:example.org intitle:lesson \"memory safety\" -unsafe",0)?;
        assert_eq!(first["items"].as_array().unwrap().len(),PAGE);
        assert!(first["items"][0].get("body").is_none());
        assert!(first["items"][0]["snippet"].as_str().unwrap().contains("memory"));
        assert_eq!(first["more"], true);
        let last = search("வணக்கம் inurl:reading after:2000-01-01",PAGE)?;
        assert_eq!(last["items"].as_array().unwrap().len(),1);
        assert_eq!(last["more"],false);
        assert_eq!(search("site:example.org -ownership Rust",0)?["items"],json!([]));
        assert_eq!(search("site:example.org before:2000-01-01",0)?["items"],json!([]));
        assert!(search("-rust",0).is_err());
        w.check()?;
        Ok(())
    }
}
