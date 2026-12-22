//! Operator-imported dictionary, phrasebook, knowledge, scholarship and news.
//! One document per transaction, indexed with SQLite FTS5, never scraped on demand.
use crate::index::Index;
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::{BufRead, BufReader, Read}, path::Path};
use url::Url;

pub const KINDS: &[&str] = &["dictionary","translation","knowledge","scholar","news"];
const MAX_LINE: usize = 64 * 1024;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub text: String,
    pub language: String,
    #[serde(default)]
    pub target_language: String,
    pub source_url: String,
    pub license: String,
    pub observed_at: i64,
    #[serde(default)]
    pub published_at: Option<i64>,
}
pub(crate) fn schema(conn: &Connection) -> Result<()> {
    conn.execute_batch("
    CREATE TABLE IF NOT EXISTS reference_entries (
      rowid INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, kind TEXT NOT NULL,
      title TEXT NOT NULL, text TEXT NOT NULL, language TEXT NOT NULL,
      target_language TEXT NOT NULL, source_url TEXT NOT NULL, license TEXT NOT NULL,
      observed_at INTEGER NOT NULL, published_at INTEGER
    );
    CREATE INDEX IF NOT EXISTS ref_kind_language ON reference_entries(kind, language, target_language);
    CREATE VIRTUAL TABLE IF NOT EXISTS reference_fts USING fts5(title,text,content='reference_entries',content_rowid='rowid',tokenize='unicode61 remove_diacritics 2');
    CREATE TRIGGER IF NOT EXISTS reference_insert AFTER INSERT ON reference_entries BEGIN
      INSERT INTO reference_fts(rowid,title,text) VALUES(new.rowid,new.title,new.text);
    END;
    CREATE TRIGGER IF NOT EXISTS reference_update AFTER UPDATE OF title,text ON reference_entries BEGIN
      INSERT INTO reference_fts(reference_fts,rowid,title,text) VALUES('delete',old.rowid,old.title,old.text);
      INSERT INTO reference_fts(rowid,title,text) VALUES(new.rowid,new.title,new.text);
    END;
    CREATE TRIGGER IF NOT EXISTS reference_delete AFTER DELETE ON reference_entries BEGIN
      INSERT INTO reference_fts(reference_fts,rowid,title,text) VALUES('delete',old.rowid,old.title,old.text);
    END;")?;
    Ok(())
}
fn language_ok(s:&str)->bool {
    (2..=35).contains(&s.len()) && s.split('-').all(|p| !p.is_empty() && p.len() <= 8 && p.bytes().all(|b|b.is_ascii_alphanumeric())) && s.as_bytes()[0].is_ascii_alphabetic()
}
pub(crate) fn valid_source(s:&str)->bool {
    s.len() <= 2048 && Url::parse(s).is_ok_and(|u| matches!(u.scheme(),"http"|"https") && u.host_str().is_some() && u.username().is_empty() && u.password().is_none())
}
impl Reference {
    fn validate(&self)->Result<()> {
        ensure!(!self.id.trim().is_empty() && self.id.len() <= 512 && KINDS.contains(&self.kind.as_str()),"Invalid reference ID or kind");
        ensure!(!self.title.trim().is_empty() && self.title.len() <= 512 && !self.text.trim().is_empty() && self.text.len() <= 8192,"Invalid title or text");
        ensure!(language_ok(&self.language) && (if self.kind == "translation" { language_ok(&self.target_language) } else { self.target_language.is_empty() }),"Invalid language or translation target");
        ensure!(valid_source(&self.source_url) && !self.license.trim().is_empty() && self.license.len()<=128, "Source URL and license are required");
        ensure!(self.observed_at >= 0 && self.published_at.map_or(true, |v| v>=0 && v<=self.observed_at),"Invalid source timestamp");
        Ok(())
    }
}
fn expression(query:&str)->Result<String> {
    ensure!(query.len()<=2048,"Reference query too long");
    let words:Vec<_> = query.split(|c:char| !c.is_alphanumeric()).filter(|s|!s.is_empty()).take(17).collect();
    ensure!(!words.is_empty() && words.len()<=16 && words.iter().all(|w| w.len()<=128),"Enter 1..16 reference words");
    Ok(words.iter().map(|w|format!("\"{w}\"")).collect::<Vec<_>>().join(" AND "))
}
fn row(r:&rusqlite::Row<'_>)->rusqlite::Result<Reference>{
    Ok(Reference {id:r.get(0)?,kind:r.get(1)?,title:r.get(2)?,text:r.get(3)?,language:r.get(4)?,target_language:r.get(5)?,source_url:r.get(6)?,license:r.get(7)?,observed_at:r.get(8)?,published_at:r.get(9)?})
}
impl Index {
    pub fn put_reference(&self, entry:&Reference)->Result<()> {
        entry.validate()?;
        self.conn.execute("INSERT INTO reference_entries(id,kind,title,text,language,target_language,source_url,license,observed_at,published_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
        ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,title=excluded.title,text=excluded.text,language=excluded.language,target_language=excluded.target_language,source_url=excluded.source_url,license=excluded.license,observed_at=excluded.observed_at,published_at=excluded.published_at",
        params![entry.id,entry.kind,entry.title,entry.text,entry.language.to_ascii_lowercase(),entry.target_language.to_ascii_lowercase(),entry.source_url,entry.license,entry.observed_at,entry.published_at])?;
        Ok(())
    }
    pub fn import_references(&self,path:impl AsRef<Path>,limit:usize)->Result<usize>{
        ensure!((1..=10_000).contains(&limit),"Import limit must be 1..10000");
        let mut reader=BufReader::with_capacity(8192,File::open(path)?);
        let mut line=Vec::new();
        let mut total=0;
        for n in 1..=limit {
            line.clear();
            if reader.by_ref().take((MAX_LINE+1) as u64).read_until(b'\n',&mut line)?==0 {break;}
            ensure!(line.len()<=MAX_LINE,"Reference line {n} too large; {total} committed");
            let record:Reference=serde_json::from_slice(&line).with_context(||format!("Invalid reference JSON at line {n}; {total} committed"))?;
            self.put_reference(&record).with_context(||format!("Invalid reference at line {n}; {total} committed"))?;
            total+=1;
        }
        Ok(total)
    }
    pub fn remove_reference(&self,id:&str)->Result<bool>{
        Ok(self.conn.execute("DELETE FROM reference_entries WHERE id=?1",[id])?!=0)
    }
    pub fn reference_count(&self,kind:&str)->Result<usize>{
        ensure!(kind.is_empty() || KINDS.contains(&kind),"Unknown reference kind");
        Ok(self.conn.query_row("SELECT count(*) FROM reference_entries WHERE (?1='' OR kind=?1)",[kind],|r|r.get(0))?)
    }
    pub fn reference_search(&self,kind:&str,query:&str,language:&str,target:&str,limit:usize)->Result<Vec<Reference>>{
        ensure!(KINDS.contains(&kind),"Unknown reference kind");
        ensure!((language.is_empty() || language_ok(language)) && (target.is_empty() || (kind=="translation" && language_ok(target))),"Invalid language filter");
        let expr=expression(query)?;
        let mut stmt=self.conn.prepare_cached("SELECT e.id,e.kind,e.title,e.text,e.language,e.target_language,e.source_url,e.license,e.observed_at,e.published_at
        FROM reference_fts JOIN reference_entries e ON e.rowid=reference_fts.rowid
        WHERE reference_fts MATCH ?1 AND e.kind=?2 AND (?3='' OR e.language=?3) AND (?4='' OR e.target_language=?4)
        ORDER BY bm25(reference_fts,6.0,1.0), e.published_at DESC, e.rowid LIMIT ?5")?;
        let hits=stmt.query_map(params![expr,kind,language.to_ascii_lowercase(),target.to_ascii_lowercase(),limit.clamp(1,20) as i64],row)?;
        Ok(hits.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn typed_search_update_removal()->Result<()> {
        let i=Index::open(":memory:")?;
        let mut e=Reference{id:"test".into(),kind:"translation".into(),title:"hello".into(),text:"வணக்கம்".into(),language:"en".into(),target_language:"ta".into(),source_url:"https://example.org/phrases".into(),license:"CC0-1.0".into(),observed_at:123,published_at:None};
        i.put_reference(&e)?;
        assert_eq!(i.reference_search("translation","hello","en","ta",10)?[0].text,"வணக்கம்");
        assert!(i.reference_search("dictionary","hello","","",10)?.is_empty());
        assert!(i.reference_search("translation","hello","","hi",10)?.is_empty());
        e.title="welcome".into(); i.put_reference(&e)?;
        assert!(i.reference_search("translation","hello","","",10)?.is_empty());
        assert_eq!(i.reference_count("translation")?,1);
        assert!(i.remove_reference("test")?);
        assert!(i.reference_search("translation","welcome","","",10)?.is_empty());
        e.source_url="javascript:alert(1)".into();
        assert!(i.put_reference(&e).is_err());
        Ok(())
    }
}
