//! One bounded JSON request per invocation. No listener, shell or temporary files.
use crate::{
    mail::Message,
    office::{self, Content, OfficeItem},
    sheet,
    workspace::{valid_id, write_new, Entry, Kind, StoredEntry, Workspace},
};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, Read};

const MAX_REQUEST: u64 = 512 * 1024;
const PAGE: usize = 24;

// Keep a stable INTEGER PRIMARY KEY for FTS even if VACUUM renumbers office_items.
// Use external content to avoid storing a second copy of every document body.
pub(crate) fn schema(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let installed: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='trigger' AND name='office_index_insert_v2')",
        [], |r| r.get(0),
    )?;
    if !installed {
        tx.execute_batch("
            DROP TRIGGER IF EXISTS doc_insert;
            DROP TRIGGER IF EXISTS doc_delete;
            DROP TRIGGER IF EXISTS doc_before_edit;
            DROP TRIGGER IF EXISTS doc_after_edit;
            DROP VIEW IF EXISTS document_text;
            CREATE TABLE IF NOT EXISTS document_keys(docid INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE);
            CREATE VIEW document_text AS
              SELECT k.docid, o.title, CASE o.kind
                WHEN 'document' THEN json_extract(o.content,'$.paragraphs')
                WHEN 'spreadsheet' THEN json_extract(o.content,'$.cells')
                WHEN 'presentation' THEN replace(replace(json_extract(o.content,'$.slides'),
                    '\"title\":',' '),'\"bullets\":',' ')
              END AS body
              FROM document_keys k JOIN office_items o ON o.id=k.id;
            CREATE VIRTUAL TABLE IF NOT EXISTS document_fts USING fts5(
              title,body,content='document_text',content_rowid='docid',tokenize='unicode61'
            );
            INSERT OR IGNORE INTO document_keys(id) SELECT id FROM office_items;
            INSERT INTO document_fts(document_fts) VALUES('rebuild');

            CREATE TRIGGER office_index_insert_v2 AFTER INSERT ON office_items BEGIN
              INSERT INTO document_keys(id) VALUES(new.id);
              INSERT INTO document_fts(rowid,title,body)
                SELECT docid,title,body FROM document_text WHERE docid=last_insert_rowid();
            END;
            CREATE TRIGGER doc_delete BEFORE DELETE ON office_items BEGIN
              INSERT INTO document_fts(document_fts,rowid,title,body)
                SELECT 'delete',docid,title,body FROM document_text
                WHERE docid=(SELECT docid FROM document_keys WHERE id=old.id);
              DELETE FROM document_keys WHERE id=old.id;
            END;
            CREATE TRIGGER doc_before_edit BEFORE UPDATE ON office_items BEGIN
              INSERT INTO document_fts(document_fts,rowid,title,body)
                SELECT 'delete',docid,title,body FROM document_text
                WHERE docid=(SELECT docid FROM document_keys WHERE id=old.id);
            END;
            CREATE TRIGGER doc_after_edit AFTER UPDATE ON office_items BEGIN
              UPDATE document_keys SET id=new.id WHERE id=old.id;
              INSERT INTO document_fts(rowid,title,body)
                SELECT docid,title,body FROM document_text
                WHERE docid=(SELECT docid FROM document_keys WHERE id=new.id);
            END;
        ")?;
    }
    tx.commit()?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Section { Note, Task, Document, Draft, Sheet, Deck }

impl Section {
    fn accepts(self, content: &Content) -> bool {
        matches!((self, content),
            (Self::Document, Content::Document { .. }) |
            (Self::Sheet, Content::Spreadsheet { .. }) |
            (Self::Deck, Content::Presentation { .. }))
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Reading { request: crate::reading::Command },
    List {
        section: Section,
        #[serde(default)] query: String,
        #[serde(default)] offset: usize,
    },
    Open { section: Section, id: String },
    Save { item: Item },
    Calculate { cells: Vec<Vec<String>> },
    Export { section: Section, id: String, revision: i64, format: String },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Item {
    section: Section,
    #[serde(default)] id: String,
    #[serde(default)] revision: i64,
    title: String,
    #[serde(default)] body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] content: Option<Content>,
    #[serde(default)] done: bool,
    #[serde(default)] from: String,
    #[serde(default)] to: String,
}

fn prefix_query(query: &str) -> Result<String> {
    ensure!(query.len() <= 512 && !query.contains('\0'), "Search supports 512 bytes.");
    let mut terms = Vec::new();
    for word in query.split_whitespace() {
        ensure!(terms.len() < 16, "Search supports 16 words.");
        if word.chars().any(char::is_alphanumeric) {
            terms.push(format!("\"{}\"*", word.replace('"', "\"\"")));
        }
    }
    ensure!(query.trim().is_empty() || !terms.is_empty(), "Enter a word to search.");
    Ok(terms.join(" AND "))
}

fn list(w: &Workspace, section: Section, query: &str, offset: usize) -> Result<Value> {
    ensure!(offset <= 10_000, "Offset outside range.");
    let expr = prefix_query(query)?;
    // SQL fragments are constants. Search input is always bound as data.
    let (table, title, done, filter, matches) = match section {
        Section::Note | Section::Task => (
            "personal_entries", "title", "done",
            if section == Section::Task { "kind='task'" } else { "kind='note'" },
            "rowid IN (SELECT rowid FROM personal_fts WHERE personal_fts MATCH ?1)",
        ),
        Section::Document | Section::Sheet | Section::Deck => (
            "office_items", "title", "0", match section {
                Section::Sheet => "kind='spreadsheet'",
                Section::Deck => "kind='presentation'",
                _ => "kind='document'",
            },
            "id IN (SELECT k.id FROM document_fts f JOIN document_keys k ON k.docid=f.rowid
             WHERE document_fts MATCH ?1)",
        ),
        Section::Draft => (
            "mail_messages", "subject", "0", "folder='draft'",
            "rowid IN (SELECT rowid FROM mail_fts WHERE mail_fts MATCH ?1)",
        ),
    };
    let condition = if expr.is_empty() { "?1=''" } else { matches };
    let mut stmt = w.conn.prepare(&format!(
        "SELECT id,{title},{done} FROM {table} WHERE {filter} AND {condition}
         ORDER BY updated_at DESC,id LIMIT ?2 OFFSET ?3"
    ))?;
    let rows = stmt.query_map(params![expr, PAGE + 1, offset], |r| {
        Ok(json!({"id":r.get::<_, String>(0)?, "title":r.get::<_, String>(1)?,
                  "done":r.get::<_, bool>(2)?}))
    })?;
    let mut items = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let more = items.len() > PAGE;
    items.truncate(PAGE);
    Ok(json!({"items":items, "more":more, "offset":offset}))
}

fn personal(w: &Workspace, section: Section, id: &str) -> Result<StoredEntry> {
    let record = w.get(id)?.context("Record no longer exists.")?;
    ensure!(matches!((section, record.entry.kind),
        (Section::Note, Kind::Note) | (Section::Task, Kind::Task)), "Wrong record type.");
    Ok(record)
}

// The native formula bar edits a single line. Keep multiline imports intact
// by rejecting them instead of turning embedded breaks into new rows/bullets.
fn editable(content: &Content) -> Result<()> {
    let single = |s: &String| !s.contains(['\n', '\r', '\0']);
    let supported = match content {
        Content::Spreadsheet { cells } => cells.iter().flatten().all(single),
        Content::Presentation { slides } => slides.iter().all(|s|
            single(&s.title) && s.bullets.iter().all(single)),
        Content::Document { paragraphs } => paragraphs.iter().all(single),
    };
    ensure!(supported, "Use the Office CLI for items with embedded line breaks.");
    Ok(())
}

fn open(w: &Workspace, section: Section, id: String) -> Result<Item> {
    let mut item = Item {
        section, id, revision: 0, title: String::new(), body: String::new(),
        done: false, from: String::new(), to: String::new(), content: None,
    };
    match section {
        Section::Note | Section::Task => {
            let record = personal(w, section, &item.id)?;
            item.title = record.entry.title;
            item.body = record.entry.body;
            item.done = record.entry.done;
            item.revision = record.revision;
        }
        Section::Document | Section::Sheet | Section::Deck => {
            let record = w.office_get(&item.id)?;
            ensure!(section.accepts(&record.item.content), "Wrong Office item type.");
            editable(&record.item.content)?;
            if let Content::Document { paragraphs } = record.item.content {
                item.body = paragraphs.join("\n");
            } else {
                item.content = Some(record.item.content);
            }
            item.title = record.item.title;
            item.revision = record.revision;
        }
        Section::Draft => {
            let record = w.mail_get(&item.id)?;
            ensure!(record.message.folder == "draft", "Only drafts can be edited.");
            item.title = record.message.subject;
            item.body = record.message.body;
            item.from = record.message.from;
            item.to = record.message.to;
            item.revision = record.revision;
        }
    }
    ensure!(!item.title.chars().any(char::is_control) && !item.body.contains('\0'),
        "Use the CLI for records with unsupported control characters.");
    Ok(item)
}

fn save(w: &mut Workspace, mut item: Item) -> Result<Item> {
    let rev = item.revision;
    ensure!(rev >= 0 && (rev == 0) == item.id.is_empty(), "Invalid new or existing record ID.");
    ensure!(item.section == Section::Draft || (item.from.is_empty() && item.to.is_empty()),
        "Only drafts use mailbox addresses.");
    ensure!(item.section == Section::Task || !item.done, "Only tasks have completion status.");
    ensure!(!item.title.chars().any(char::is_control) && !item.body.contains('\0'),
        "Unsupported control character.");
    match &item.content {
        Some(content) => {
            ensure!(matches!(item.section, Section::Sheet | Section::Deck)
                && item.section.accepts(content) && item.body.is_empty(), "Unexpected Office content.");
            editable(content)?;
        }
        None => ensure!(!matches!(item.section, Section::Sheet | Section::Deck), "Missing Office content."),
    }
    if rev == 0 {
        item.id = w.conn.query_row("SELECT 'native-' || lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    }
    item.revision = match item.section {
        Section::Note | Section::Task => {
            let mut entry = if rev == 0 {
                Entry {
                    id: item.id.clone(),
                    kind: if item.section == Section::Task { Kind::Task } else { Kind::Note },
                    title: String::new(), body: String::new(), done: false,
                    due_at: None, end_at: None, email: String::new(), phone: String::new(),
                }
            } else {
                // Keep CLI-only metadata such as a task's due time.
                personal(w, item.section, &item.id)?.entry
            };
            entry.title.clone_from(&item.title);
            entry.body.clone_from(&item.body);
            entry.done = item.done;
            w.put(&entry, rev)?.revision
        }
        Section::Document | Section::Sheet | Section::Deck => {
            if rev != 0 { open(w, item.section, item.id.clone())?; }
            let content = if let Some(content) = item.content.take() {
                content
            } else {
                ensure!(!item.body.contains('\r'), "Use LF line breaks in documents.");
                ensure!(item.body.split('\n').count() <= 128, "Documents support 128 paragraphs.");
                Content::Document {
                    paragraphs: item.body.split('\n').map(str::to_owned).collect(),
                }
            };
            let record = w.office_put(&OfficeItem {
                id: item.id.clone(), title: item.title.clone(), content,
            }, rev)?;
            if item.section != Section::Document { item.content = Some(record.item.content); }
            record.revision
        }
        Section::Draft => {
            let read = if rev == 0 { false } else {
                let old = w.mail_get(&item.id)?.message;
                ensure!(old.folder == "draft", "Only drafts can be edited.");
                old.read
            };
            w.mail_put(&Message {
                id: item.id.clone(), from: item.from.clone(), to: item.to.clone(),
                subject: item.title.clone(), body: item.body.clone(), folder: "draft".into(), read,
            }, rev)?.revision
        }
    };
    Ok(item)
}

fn export(w: &Workspace, section: Section, id: &str, revision: i64, format: &str) -> Result<Value> {
    ensure!(valid_id(id), "Invalid Office ID.");
    let record = w.office_get(id)?;
    ensure!(record.revision == revision, "Record changed. Reopen it before exporting.");
    ensure!(section.accepts(&record.item.content), "Wrong Office item type.");
    ensure!(matches!((section, format),
        (Section::Sheet, "csv") | (Section::Deck | Section::Document, "html")),
        "Unsupported desktop export format.");
    let output = office::render(&record.item, format)?;
    let db = std::path::Path::new(w.conn.path().context("Missing file database.")?);
    let dir = db.parent().context("Missing export folder.")?.join("Exports");
    std::fs::create_dir_all(&dir)?;
    ensure!(std::fs::symlink_metadata(&dir)?.is_dir(), "Expected a regular export directory.");
    let path = dir.join(format!("Akshaya-{id}-r{revision}.{format}"));
    write_new(&path, output.as_bytes())
        .with_context(|| format!("Cannot create {}. Existing files are kept.", path.display()))?;
    Ok(json!({"path":path}))
}

pub(crate) fn run(w: &mut Workspace) -> Result<()> {
    let mut data = Vec::new();
    io::stdin().lock().take(MAX_REQUEST + 1).read_to_end(&mut data)?;
    ensure!(data.len() <= MAX_REQUEST as usize, "Desktop request exceeds 512 KiB.");
    let result = match serde_json::from_slice::<Request>(&data)? {
        Request::Reading { request } => crate::reading::run(w, request)?,
        Request::List { section, query, offset } => list(w, section, &query, offset)?,
        Request::Open { section, id } => serde_json::to_value(open(w, section, id)?)?,
        Request::Save { item } => serde_json::to_value(save(w, item)?)?,
        Request::Calculate { cells } => json!({"values":sheet::values(&cells)?}),
        Request::Export { section, id, revision, format } => export(w, section, &id, revision, &format)?,
    };
    serde_json::to_writer(io::stdout().lock(), &result)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_existing_docs_and_keep_index_in_sync() -> Result<()> {
        let conn = Connection::open_in_memory()?;
        crate::office::schema(&conn)?;
        let mut w = Workspace { conn };
        let mut item = OfficeItem {
            id: "old".into(), title: "Earlier".into(),
            content: Content::Document { paragraphs: vec!["அறிவியல்".into()] },
        };
        w.office_put(&item, 0)?;
        schema(&w.conn)?;
        schema(&w.conn)?;
        assert_eq!(list(&w, Section::Document, "அறிவியல்", 0)?["items"][0]["id"], "old");
        item.content = Content::Spreadsheet { cells: vec![vec!["42".into()]] };
        w.office_put(&item, 1)?;
        assert_eq!(list(&w, Section::Document, "Earlier", 0)?["items"], json!([]));
        assert!(open(&w, Section::Document, item.id).is_err());
        Ok(())
    }

    #[test]
    fn page_summaries_and_preserve_due_time() -> Result<()> {
        let mut w = Workspace::init(Connection::open_in_memory()?)?;
        for i in 0..=PAGE {
            w.put(&Entry {
                id: format!("task-{i}"), kind: Kind::Task, done: false, title: "Read".into(),
                body: "weekly".into(), due_at: Some(1700000000), end_at: None,
                email: String::new(), phone: String::new(),
            }, 0)?;
        }
        let page = list(&w, Section::Task, "wee", 0)?;
        assert_eq!(page["more"], true);
        assert_eq!(page["items"].as_array().unwrap().len(), PAGE);
        let next = list(&w, Section::Task, "wee", PAGE)?;
        assert_eq!(next["more"], false);
        assert_eq!(next["items"].as_array().unwrap().len(), 1);
        assert!(open(&w, Section::Note, "task-0".into()).is_err());
        let mut task = open(&w, Section::Task, "task-0".into())?;
        task.done = true;
        save(&mut w, task)?;
        assert_eq!(w.get("task-0")?.unwrap().entry.due_at, Some(1700000000));
        Ok(())
    }
}
