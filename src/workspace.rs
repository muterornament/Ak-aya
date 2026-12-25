//! Local, single-operator productivity database. Never opened by the HTTP search server.
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const MAX_RECORDS: i64 = 10_000;
pub const MAX_BODY: usize = 16 * 1024;
const MAX_QUERY: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Note, Task, Event, Contact,
}
impl Kind {
    pub fn as_str(self) -> &'static str {
        match self { Self::Note => "note", Self::Task => "task", Self::Event => "event", Self::Contact => "contact" }
    }
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "note" => Ok(Self::Note), "task" => Ok(Self::Task), "event" => Ok(Self::Event), "contact" => Ok(Self::Contact),
            _ => bail!("expected note, task, event or contact"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    #[serde(default)] pub body: String,
    #[serde(default)] pub due_at: Option<i64>,
    #[serde(default)] pub end_at: Option<i64>,
    #[serde(default)] pub done: bool,
    #[serde(default)] pub email: String,
    #[serde(default)] pub phone: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct StoredEntry {
    #[serde(flatten)] pub entry: Entry,
    pub revision: i64,
    pub updated_at: i64,
}
pub(crate) fn now() -> Result<i64> {
    Ok(i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())?)
}
fn valid_timestamp(t: Option<i64>) -> bool {
    t.map_or(true,|v| (0..=253_402_300_799).contains(&v))
}
impl Entry {
    fn validate(&self) -> Result<()> {
        ensure!(!self.id.is_empty() && self.id.len()<=64 && self.id.bytes().all(|b|b.is_ascii_alphanumeric() || b == b'-' || b == b'_'), "invalid ID");
        ensure!(!self.title.trim().is_empty() && self.title.len() <= 256 && self.body.len() <= MAX_BODY, "title or body outside limits");
        ensure!(valid_timestamp(self.due_at) && valid_timestamp(self.end_at), "timestamp outside valid range");
        ensure!(self.kind == Kind::Task || !self.done, "only tasks can be completed");
        ensure!(self.kind == Kind::Contact || (self.email.is_empty() && self.phone.is_empty()), "contact fields only belong to contacts");
        ensure!(self.email.len()<=256 && self.phone.len()<=64 && !self.email.chars().any(char::is_control) && !self.phone.chars().any(char::is_control), "invalid contact fields");
        match self.kind {
            Kind::Event => ensure!(matches!((self.due_at,self.end_at),(Some(a),Some(b)) if a < b),"event needs start and end timestamps, with end after start"),
            Kind::Task => ensure!(self.end_at.is_none(),"tasks have a due time, not an end time"),
            _ => ensure!(self.due_at.is_none() && self.end_at.is_none(),"dates are only supported on tasks and events"),
        }
        Ok(())
    }
}

pub struct Workspace {
    pub(crate) conn: Connection,
}
const SELECT: &str = "e.id,e.kind,e.title,e.body,e.due_at,e.end_at,e.done,e.email,e.phone,e.revision,e.updated_at";
fn decode_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredEntry> {
    let kind: String = row.get(1)?;
    let kind = match kind.as_str() {
        "note" => Kind::Note,"task" => Kind::Task,"event" => Kind::Event,"contact" => Kind::Contact,
        _ => return Err(rusqlite::Error::InvalidQuery),
    };
    Ok(StoredEntry {
        entry: Entry { id:row.get(0)?, kind,title:row.get(2)?,body:row.get(3)?,due_at:row.get(4)?,end_at:row.get(5)?,done:row.get(6)?,email:row.get(7)?,phone:row.get(8)? },
        revision:row.get(9)?,updated_at:row.get(10)?,
    })
}
impl Workspace {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path=path.as_ref();
        // Only local files, no URI mode or search-index database reuse.
        ensure!(path != Path::new(":memory:"), "use a regular workspace database path");
        if let Some(parent)=path.parent().filter(|p|!p.as_os_str().is_empty()) { fs::create_dir_all(parent)?; }
        if !path.exists() {
            let mut options=OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
            match options.open(path) {
                Ok(_) => {},
                Err(e) if e.kind()==io::ErrorKind::AlreadyExists => {},
                Err(e)=>return Err(e.into()),
            }
        }
        ensure!(fs::symlink_metadata(path)?.file_type().is_file(),"workspace must be a regular file, not a symlink");
        let conn=Connection::open(path)?;
        Self::init(conn)
    }
    pub(crate) fn init(conn:Connection)->Result<Self> {
        conn.busy_timeout(Duration::from_secs(3))?;
        // Do not accidentally attach private tables to another database.
        let app_id:i64=conn.query_row("PRAGMA application_id",[],|r|r.get(0))?;
        const APPLICATION_ID:i64=0x414B5753; // AKWS
        let tables:i64=conn.query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",[],|r|r.get(0))?;
        ensure!(app_id==APPLICATION_ID || (app_id==0 && tables==0),"not an Akṣaya workspace database");
        conn.pragma_update(None,"application_id",APPLICATION_ID)?;
        conn.execute_batch("
            PRAGMA foreign_keys=ON;
            PRAGMA journal_mode=DELETE;
            PRAGMA secure_delete=ON;
            PRAGMA temp_store=FILE;
            PRAGMA cache_size=-512;
            PRAGMA max_page_count=65536;
            CREATE TABLE IF NOT EXISTS personal_entries(
              rowid INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL,
              kind TEXT NOT NULL CHECK(kind IN ('note','task','event','contact')),
              title TEXT NOT NULL, body TEXT NOT NULL, due_at INTEGER, end_at INTEGER,
              done INTEGER NOT NULL CHECK(done IN (0,1)), email TEXT NOT NULL, phone TEXT NOT NULL,
              revision INTEGER NOT NULL CHECK(revision>=1), updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS personal_kind_due ON personal_entries(kind,due_at);
            CREATE VIRTUAL TABLE IF NOT EXISTS personal_fts USING fts5(title,body,email,phone,content='personal_entries',content_rowid='rowid',tokenize='unicode61');
            CREATE TRIGGER IF NOT EXISTS personal_insert AFTER INSERT ON personal_entries BEGIN
              INSERT INTO personal_fts(rowid,title,body,email,phone) VALUES(new.rowid,new.title,new.body,new.email,new.phone);
            END;
            CREATE TRIGGER IF NOT EXISTS personal_delete AFTER DELETE ON personal_entries BEGIN
              INSERT INTO personal_fts(personal_fts,rowid,title,body,email,phone) VALUES('delete',old.rowid,old.title,old.body,old.email,old.phone);
            END;
            CREATE TRIGGER IF NOT EXISTS personal_update AFTER UPDATE OF title,body,email,phone ON personal_entries BEGIN
              INSERT INTO personal_fts(personal_fts,rowid,title,body,email,phone) VALUES('delete',old.rowid,old.title,old.body,old.email,old.phone);
              INSERT INTO personal_fts(rowid,title,body,email,phone) VALUES(new.rowid,new.title,new.body,new.email,new.phone);
            END;
        ")?;
        crate::vault::schema(&conn)?;
        crate::office::schema(&conn)?;
        crate::mail::schema(&conn)?;
        crate::desktop::schema(&conn)?;
        crate::reading::schema(&conn)?;
        Ok(Self{conn})
    }
    pub fn get(&self,id:&str)->Result<Option<StoredEntry>>{
        Ok(self.conn.query_row(&format!("SELECT {SELECT} FROM personal_entries e WHERE id=?1"),[id],decode_entry).optional()?)
    }
    /// Revision 0 creates an entry; all edits require the exact last known revision.
    pub fn put(&mut self,entry:&Entry,expected:i64)->Result<StoredEntry>{
        entry.validate()?;
        ensure!(expected>=0,"invalid expected revision");
        let tx=self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current:Option<i64>=tx.query_row("SELECT revision FROM personal_entries WHERE id=?1",[&entry.id],|r|r.get(0)).optional()?;
        ensure!(current.unwrap_or(0)==expected,"revision conflict (current {})", current.unwrap_or(0));
        if current.is_none() {
            let count:i64=tx.query_row("SELECT count(*) FROM personal_entries",[],|r|r.get(0))?;
            ensure!(count<MAX_RECORDS,"workspace record limit reached");
        }
        let revision=expected.checked_add(1).context("revision overflow")?;
        let updated_at=now()?;
        tx.execute("INSERT INTO personal_entries(id,kind,title,body,due_at,end_at,done,email,phone,revision,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11) ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,title=excluded.title,body=excluded.body,due_at=excluded.due_at,end_at=excluded.end_at,done=excluded.done,email=excluded.email,phone=excluded.phone,revision=excluded.revision,updated_at=excluded.updated_at",
            params![entry.id,entry.kind.as_str(),entry.title,entry.body,entry.due_at,entry.end_at,entry.done,entry.email,entry.phone,revision,updated_at])?;
        tx.commit()?;
        Ok(StoredEntry{entry:entry.clone(),revision,updated_at})
    }
    pub fn delete(&mut self,id:&str,expected:i64)->Result<()>{
        ensure!(expected>0,"deletion needs a positive expected revision");
        ensure!(self.conn.execute("DELETE FROM personal_entries WHERE id=?1 AND revision=?2",params![id,expected])?==1,"missing entry or revision conflict");
        Ok(())
    }
    pub fn list(&self,kind:Option<Kind>,limit:usize,offset:usize)->Result<Vec<StoredEntry>>{
        ensure!((1..=100).contains(&limit) && offset<=MAX_RECORDS as usize,"invalid pagination");
        let sql=format!("SELECT {SELECT} FROM personal_entries e WHERE (?1 IS NULL OR kind=?1) ORDER BY updated_at DESC,id LIMIT ?2 OFFSET ?3");
        let mut stmt=self.conn.prepare(&sql)?;
        let rows=stmt.query_map(params![kind.map(Kind::as_str),limit as i64,offset as i64],decode_entry)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn search(&self,query:&str,kind:Option<Kind>)->Result<Vec<StoredEntry>>{
        ensure!(query.len()<=MAX_QUERY,"query too long");
        let words:Vec<_>=query.split(|c:char| !c.is_alphanumeric()).filter(|w|!w.is_empty()).take(17).collect();
        ensure!(!words.is_empty() && words.len()<=16,"enter 1..16 search words");
        let expression=words.iter().map(|w|format!("\"{w}\"")).collect::<Vec<_>>().join(" AND ");
        let sql=format!("SELECT {SELECT} FROM personal_fts JOIN personal_entries e ON e.rowid=personal_fts.rowid WHERE personal_fts MATCH ?1 AND (?2 IS NULL OR e.kind=?2) ORDER BY bm25(personal_fts),e.id LIMIT 30");
        let mut stmt=self.conn.prepare(&sql)?;
        let rows=stmt.query_map(params![expression,kind.map(Kind::as_str)],decode_entry)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    /// Overlap with [start,end) in UTC, including events crossing the lower boundary.
    pub fn agenda(&self,start:i64,end:i64)->Result<Vec<StoredEntry>>{
        ensure!(valid_timestamp(Some(start)) && valid_timestamp(Some(end)) && start<end,"invalid calendar interval");
        let sql=format!("SELECT {SELECT} FROM personal_entries e WHERE (kind='event' AND due_at<?2 AND end_at>?1) OR (kind='task' AND done=0 AND due_at>=?1 AND due_at<?2) ORDER BY due_at,id LIMIT 100");
        let mut stmt=self.conn.prepare(&sql)?;
        let rows=stmt.query_map(params![start,end],decode_entry)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    /// Stream a portable JSONL export, without holding all records in memory.
    pub fn export(&self,mut out:impl Write)->Result<usize>{
        let sql=format!("SELECT {SELECT} FROM personal_entries e ORDER BY id");
        let mut stmt=self.conn.prepare(&sql)?;
        let mut rows=stmt.query([])?;
        let mut count=0;
        while let Some(row)=rows.next()?{
            let item=decode_entry(row)?;
            serde_json::to_writer(&mut out,&item)?;
            out.write_all(b"\n")?;
            count+=1;
        }
        Ok(count)
    }
    pub fn check(&self)->Result<()> {
        let result:String=self.conn.query_row("PRAGMA quick_check",[],|r|r.get(0))?;
        ensure!(result=="ok","workspace integrity check: {result}");
        self.conn.execute("INSERT INTO personal_fts(personal_fts,rank) VALUES('integrity-check',1)",[])?;
        self.conn.execute("INSERT INTO mail_fts(mail_fts,rank) VALUES('integrity-check',1)",[])?;
        self.conn.execute("INSERT INTO document_fts(document_fts,rank) VALUES('integrity-check',1)",[])?;
        self.conn.execute("INSERT INTO reading_fts(reading_fts,rank) VALUES('integrity-check',1)",[])?;
        let failures:i64=self.conn.query_row("SELECT count(*) FROM pragma_foreign_key_check",[],|r|r.get(0))?;
        ensure!(failures==0,"workspace foreign key violations");
        Ok(())
    }
}
pub(crate) fn valid_id(s:&str)->bool{
    !s.is_empty() && s.len()<=64 && s.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'-' || b==b'_')
}
pub(crate) fn read_limited(path:impl AsRef<Path>,max:usize)->Result<Vec<u8>>{
    let path=path.as_ref();
    let meta=fs::metadata(path)?;
    ensure!(meta.is_file() && meta.len()<=max as u64,"expected a regular file within the size limit");
    let file=fs::File::open(path)?;
    ensure!(file.metadata()?.is_file(),"expected a regular file");
    let mut data=Vec::new();file.take(max as u64+1).read_to_end(&mut data)?;
    ensure!(data.len()<=max,"input file exceeds limit");
    Ok(data)
}
pub(crate) fn write_new(path:impl AsRef<Path>,data:&[u8])->Result<()>{
    let path=path.as_ref();
    let mut options=OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(path)?;
    let result=file.write_all(data).and_then(|_|file.sync_all());
    drop(file);
    if result.is_err(){fs::remove_file(path).context("could not remove incomplete export")?;}
    result.map_err(Into::into)
}
fn json<T:Serialize>(value:T)->Result<()>{
    println!("{}",serde_json::to_string_pretty(&value)?);
    Ok(())
}
pub const HELP:&str="workspace DB COMMAND\n  put FILE.json [EXPECTED_REVISION] (0=new)\n  get ID\n  delete ID EXPECTED_REVISION\n  list [note|task|event|contact|all] [OFFSET]\n  search QUERY\n  agenda START_UNIX END_UNIX\n  export (JSONL to stdout)\n  check\n  file-add PATH\n  file-list [OFFSET]\n  file-get ID DESTINATION\n  file-verify ID\n  file-remove ID\n  desktop (one JSON request on stdin)\n  office --help\n  mail --help";

pub fn command(mut args:impl Iterator<Item=String>)->Result<()>{
    let Some(db)=args.next() else { println!("{HELP}");return Ok(()) };
    if db=="--help" || db=="help" {println!("{HELP}");return Ok(())}
    let action=args.next().context("missing workspace command")?;
    let rest:Vec<String>=args.collect();
    if action=="office" {return crate::office::command(&db,&rest)}
    if action=="mail" {return crate::mail::command(&db,&rest)}
    let (min,max)=match action.as_str(){
        "put"=>(1,2),"get"|"file-add"|"file-verify"|"file-remove"=>(1,1),
        "delete"|"agenda"|"file-get"=>(2,2),"list"=>(0,2),"file-list"=>(0,1),
        "export"|"check"|"desktop"=>(0,0),"search"=>(1,64),
        _=>bail!("unknown workspace command; use workspace --help"),
    };
    ensure!((min..=max).contains(&rest.len()),"wrong number of arguments; use workspace --help");
    let mut args=rest.into_iter();
    let mut w=Workspace::open(db)?;

    match action.as_str(){
        "put"=>{
            let file=args.next().context("missing JSON file")?;
            let expected=args.next().map(|s|s.parse()).transpose()?.unwrap_or(0);
            let mut data=Vec::new();
            fs::File::open(file)?.take(128*1024+1).read_to_end(&mut data)?;
            ensure!(data.len()<=128*1024,"JSON file exceeds size limit");
            json(w.put(&serde_json::from_slice(&data)?,expected)?)?;
        }
        "get"=>json(w.get(&args.next().context("missing ID")?)?.context("entry not found")?)?,
        "delete"=>w.delete(&args.next().context("missing ID")?,args.next().context("missing revision")?.parse()?)?,
        "list"=>{
            let kind=args.next().unwrap_or_else(||"all".into());
            let kind=if kind=="all"{None}else{Some(Kind::parse(&kind)?)};
            let offset=args.next().map(|s|s.parse()).transpose()?.unwrap_or(0);
            json(w.list(kind,30,offset)?)?;
        }
        "search"=>{let query=args.by_ref().collect::<Vec<_>>().join(" ");json(w.search(&query,None)?)?;}
        "agenda"=>json(w.agenda(args.next().context("missing start")?.parse()?,args.next().context("missing end")?.parse()?)?)?,
        "desktop"=>crate::desktop::run(&mut w)?,
        "export"=>{w.export(io::stdout().lock())?;}
        "check"=>{w.check()?;println!("Workspace integrity checks passed");}
        "file-add"=>json(w.file_add(args.next().context("missing source file")?)?)?,
        "file-list"=>json(w.file_list(args.next().map(|s|s.parse()).transpose()?.unwrap_or(0))?)?,
        "file-get"=>w.file_get(args.next().context("missing file ID")?.parse()?,args.next().context("missing destination")?)?,
        "file-verify"=>{w.file_verify(args.next().context("missing file ID")?.parse()?)?;println!("File verified");}
        "file-remove"=>w.file_remove(args.next().context("missing file ID")?.parse()?)?,
        _=>bail!("unknown workspace command; use workspace --help"),
    }
    ensure!(args.next().is_none(),"unexpected workspace argument");
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    fn entry(id:&str,kind:Kind)->Entry{Entry{id:id.into(),kind,title:"Rust planner".into(),body:"build notes".into(),due_at:None,end_at:None,done:false,email:String::new(),phone:String::new()}}
    #[test]
    fn personal_records_and_revisions()->Result<()>{
        let mut w=Workspace::init(Connection::open_in_memory()?)?;
        let mut e=entry("note-1",Kind::Note);
        assert_eq!(w.put(&e,0)?.revision,1);
        assert!(w.put(&e,0).is_err());
        assert_eq!(w.search("build",None)?.len(),1);
        e.body="updated".into();
        assert_eq!(w.put(&e,1)?.revision,2);
        assert!(w.search("build",None)?.is_empty());
        assert_eq!(w.search("updated",Some(Kind::Note))?.len(),1);
        assert!(w.delete(&e.id,1).is_err());
        w.delete(&e.id,2)?;
        assert!(w.get(&e.id)?.is_none());
        w.check()?;
        Ok(())
    }
    #[test]
    fn agenda_and_export()->Result<()>{
        let mut w=Workspace::init(Connection::open_in_memory()?)?;
        let mut event=entry("meeting",Kind::Event);
        event.due_at=Some(100);event.end_at=Some(200);
        w.put(&event,0)?;
        let mut task=entry("todo",Kind::Task);task.due_at=Some(160);
        w.put(&task,0)?;
        assert_eq!(w.agenda(150,180)?.len(),2);
        task.done=true;w.put(&task,1)?;
        assert_eq!(w.agenda(150,180)?.len(),1);
        assert!(w.agenda(200,300)?.is_empty());
        event.end_at=Some(90);assert!(w.put(&event,1).is_err());
        let mut data=Vec::new();assert_eq!(w.export(&mut data)?,2);
        assert_eq!(String::from_utf8(data)?.lines().count(),2);
        Ok(())
    }
}
