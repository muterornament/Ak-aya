//! Local mailbox import, drafts, folders and search. No SMTP/IMAP listener or sending.
use crate::workspace::{now,valid_id,read_limited,write_new,Workspace};
use anyhow::{bail,ensure,Context,Result};
use rusqlite::{params,Connection,OptionalExtension,TransactionBehavior};
use serde::{Deserialize,Serialize};
use std::{collections::HashMap,path::Path,time::{Duration,UNIX_EPOCH}};

const MAX_MESSAGES:i64=5_000;
const MAX_BODY:usize=64*1024;
const MAX_FILE:usize=128*1024;
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message{
    pub id:String,pub from:String,pub to:String,pub subject:String,pub body:String,
    pub folder:String,#[serde(default)]pub read:bool,
}
#[derive(Clone,Debug,Serialize)]
pub struct StoredMessage{pub message:Message,pub revision:i64,pub updated_at:i64}
#[derive(Debug,Serialize)]
pub struct Summary{pub id:String,pub from:String,pub to:String,pub subject:String,pub folder:String,pub read:bool,pub revision:i64,pub updated_at:i64}
fn folder(s:&str)->bool{matches!(s,"inbox"|"draft"|"archive"|"trash")}
/// Intentionally accepts only simple ASCII mailbox addresses without display names.
fn address(s:&str)->bool{
    if s.len()>254 || !s.is_ascii(){return false}
    let Some((local,domain))=s.split_once('@')else{return false};
    !local.is_empty()&&local.len()<=64&&!local.starts_with('.')&&!local.ends_with('.')&&!local.contains("..")
    &&local.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'|b'+'|b'-'))
    &&domain.contains('.')&&domain.split('.').all(|part|!part.is_empty()&&part.len()<=63&&!part.starts_with('-')&&!part.ends_with('-')&&part.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'))
}
impl Message{
    fn validate(&self)->Result<()>{
        ensure!(valid_id(&self.id)&&folder(&self.folder),"invalid message ID or folder");
        ensure!(address(&self.from)&&address(&self.to),"one simple ASCII mailbox address per from/to field is required");
        ensure!(!self.subject.trim().is_empty()&&self.subject.len()<=200&&!self.subject.contains("=?")&&self.subject.bytes().all(|b|(32..=126).contains(&b)),"subject must contain 1..200 printable ASCII bytes");
        ensure!(self.body.len()<=MAX_BODY&&!self.body.contains('\0'),"message body exceeds 64 KiB or contains NUL");
        Ok(())
    }
}
pub(crate) fn schema(conn:&Connection)->Result<()>{
    conn.execute_batch("
    CREATE TABLE IF NOT EXISTS mail_messages(
      rowid INTEGER PRIMARY KEY,id TEXT NOT NULL UNIQUE, sender TEXT NOT NULL, recipient TEXT NOT NULL,
      subject TEXT NOT NULL, body TEXT NOT NULL, folder TEXT NOT NULL CHECK(folder IN ('inbox','draft','archive','trash')),
      is_read INTEGER NOT NULL CHECK(is_read IN (0,1)), revision INTEGER NOT NULL CHECK(revision>=1), updated_at INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS mail_folder_updated ON mail_messages(folder,updated_at);
    CREATE VIRTUAL TABLE IF NOT EXISTS mail_fts USING fts5(sender,recipient,subject,body,content='mail_messages',content_rowid='rowid',tokenize='unicode61');
    CREATE TRIGGER IF NOT EXISTS mail_insert AFTER INSERT ON mail_messages BEGIN
      INSERT INTO mail_fts(rowid,sender,recipient,subject,body) VALUES(new.rowid,new.sender,new.recipient,new.subject,new.body);
    END;
    CREATE TRIGGER IF NOT EXISTS mail_delete AFTER DELETE ON mail_messages BEGIN
      INSERT INTO mail_fts(mail_fts,rowid,sender,recipient,subject,body) VALUES('delete',old.rowid,old.sender,old.recipient,old.subject,old.body);
    END;
    CREATE TRIGGER IF NOT EXISTS mail_update AFTER UPDATE OF sender,recipient,subject,body ON mail_messages BEGIN
      INSERT INTO mail_fts(mail_fts,rowid,sender,recipient,subject,body) VALUES('delete',old.rowid,old.sender,old.recipient,old.subject,old.body);
      INSERT INTO mail_fts(rowid,sender,recipient,subject,body) VALUES(new.rowid,new.sender,new.recipient,new.subject,new.body);
    END;")?;
    Ok(())
}
const SUMMARY:&str="m.id,m.sender,m.recipient,m.subject,m.folder,m.is_read,m.revision,m.updated_at";
fn summary(r:&rusqlite::Row<'_>)->rusqlite::Result<Summary>{Ok(Summary{id:r.get(0)?,from:r.get(1)?,to:r.get(2)?,subject:r.get(3)?,folder:r.get(4)?,read:r.get(5)?,revision:r.get(6)?,updated_at:r.get(7)?})}
impl Workspace{
    pub fn mail_put(&mut self,message:&Message,expected:i64)->Result<StoredMessage>{
        message.validate()?;
        ensure!(expected>=0,"invalid revision");
        let tx=self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current:Option<i64>=tx.query_row("SELECT revision FROM mail_messages WHERE id=?1",[&message.id],|r|r.get(0)).optional()?;
        ensure!(current.unwrap_or(0)==expected,"revision conflict");
        if current.is_none(){ensure!(tx.query_row("SELECT count(*) FROM mail_messages",[],|r|r.get::<_,i64>(0))?<MAX_MESSAGES,"mailbox item limit reached")}
        let revision=expected.checked_add(1).context("revision overflow")?;let updated_at=now()?;
        tx.execute("INSERT INTO mail_messages(id,sender,recipient,subject,body,folder,is_read,revision,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(id) DO UPDATE SET sender=excluded.sender,recipient=excluded.recipient,subject=excluded.subject,body=excluded.body,folder=excluded.folder,is_read=excluded.is_read,revision=excluded.revision,updated_at=excluded.updated_at",
            params![message.id,message.from,message.to,message.subject,message.body,message.folder,message.read,revision,updated_at])?;
        tx.commit()?;
        Ok(StoredMessage{message:message.clone(),revision,updated_at})
    }
    pub fn mail_get(&self,id:&str)->Result<StoredMessage>{
        self.conn.query_row("SELECT id,sender,recipient,subject,body,folder,is_read,revision,updated_at FROM mail_messages WHERE id=?1",[id],|r|
            Ok(StoredMessage{message:Message{id:r.get(0)?,from:r.get(1)?,to:r.get(2)?,subject:r.get(3)?,body:r.get(4)?,folder:r.get(5)?,read:r.get(6)?},revision:r.get(7)?,updated_at:r.get(8)?})).optional()?.context("message not found")
    }
    pub fn mail_list(&self,which:&str,offset:usize)->Result<Vec<Summary>>{
        ensure!((folder(which)||which=="all")&&offset<=MAX_MESSAGES as usize,"invalid mailbox filter");
        let sql=format!("SELECT {SUMMARY} FROM mail_messages m WHERE (?1='all' OR m.folder=?1) ORDER BY m.updated_at DESC,m.id LIMIT 50 OFFSET ?2");
        let mut stmt=self.conn.prepare(&sql)?;
        let rows=stmt.query_map(params![which,offset as i64],summary)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn mail_search(&self,query:&str)->Result<Vec<Summary>>{
        ensure!(query.len()<=512,"query too long");
        let words:Vec<_>=query.split(|c:char|!c.is_alphanumeric()).filter(|s|!s.is_empty()).take(17).collect();
        ensure!(!words.is_empty()&&words.len()<=16,"enter 1..16 words");
        let expr=words.iter().map(|w|format!("\"{w}\"")).collect::<Vec<_>>().join(" AND ");
        let sql=format!("SELECT {SUMMARY} FROM mail_fts JOIN mail_messages m ON m.rowid=mail_fts.rowid WHERE mail_fts MATCH ?1 AND m.folder!='trash' ORDER BY bm25(mail_fts),m.id LIMIT 50");
        let mut stmt=self.conn.prepare(&sql)?;
        let rows=stmt.query_map([expr],summary)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn mail_move(&mut self,id:&str,to:&str,expected:i64)->Result<StoredMessage>{
        ensure!(folder(to),"invalid destination folder");
        let mut m=self.mail_get(id)?.message;m.folder=to.into();self.mail_put(&m,expected)
    }
    pub fn mail_mark(&mut self,id:&str,read:bool,expected:i64)->Result<StoredMessage>{
        let mut m=self.mail_get(id)?.message;m.read=read;self.mail_put(&m,expected)
    }
    pub fn mail_delete(&mut self,id:&str,expected:i64)->Result<()>{
        ensure!(expected>0&&self.conn.execute("DELETE FROM mail_messages WHERE id=?1 AND revision=?2 AND folder='trash'",params![id,expected])?==1,"move message to trash first; missing ID or revision conflict");
        Ok(())
    }
    pub fn mail_import(&mut self,id:&str,path:impl AsRef<Path>)->Result<StoredMessage>{
        let input=String::from_utf8(read_limited(path,MAX_FILE)?)?;
        self.mail_put(&parse_eml(id,&input)?,0)
    }
    pub fn mail_export(&self,id:&str,path:impl AsRef<Path>)->Result<()>{
        write_new(path,render_eml(&self.mail_get(id)?)?.as_bytes())
    }
}
/// Strict UTF-8/plain text subset; unsupported headers or MIME encodings never
/// silently become rendered HTML, attachments, or an SMTP delivery.
pub fn parse_eml(id:&str,raw:&str)->Result<Message>{
    ensure!(raw.len()<=MAX_FILE&&!raw.contains('\0'),"invalid message size");
    let normalized=raw.replace("\r\n","\n");
    ensure!(!normalized.contains('\r'),"bare CR is not supported");
    let (head,body)=normalized.split_once("\n\n").context("missing header/body separator")?;
    ensure!(head.len()<=8192,"header block too large");
    let mut headers:HashMap<String,String>=HashMap::new();
    for line in head.lines(){
        ensure!(!line.starts_with(|ch:char|matches!(ch,' '|'\t'))&&line.len()<=998,"folded or oversized headers are unsupported");
        let (key,value)=line.split_once(':').context("malformed mail header")?;
        ensure!(!key.is_empty()&&key.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')&&value.bytes().all(|b|b==b'\t'||(32..=126).contains(&b)),"invalid or non-ASCII header");
        let old=headers.insert(key.to_ascii_lowercase(),value.trim().to_owned());
        ensure!(old.is_none(),"duplicate headers are unsupported");
    }
    let ct=headers.get("content-type").map(String::as_str).unwrap_or("text/plain");
    let ct=ct.to_ascii_lowercase().replace(' ',"");
    ensure!(matches!(ct.as_str(),"text/plain"|"text/plain;charset=utf-8"|"text/plain;charset=\"utf-8\""|"text/plain;charset=us-ascii"|"text/plain;charset=\"us-ascii\""),"only UTF-8 or ASCII text/plain is supported");
    let encoding=headers.get("content-transfer-encoding").map(|s|s.to_ascii_lowercase()).unwrap_or_else(||"7bit".into());
    ensure!(matches!(encoding.as_str(),"7bit"|"8bit"),"only 7bit or 8bit bodies are supported");
    if encoding=="7bit" || ct.contains("us-ascii"){ensure!(body.is_ascii(),"non-ASCII body declared ASCII")}
    ensure!(!headers.contains_key("content-disposition"),"attachments are unsupported");
    let m=Message{id:id.into(),from:headers.remove("from").context("missing From")?,to:headers.remove("to").context("missing To")?,subject:headers.remove("subject").context("missing Subject")?,body:body.into(),folder:"inbox".into(),read:false};
    m.validate()?;ensure!(!m.subject.contains("=?"),"encoded subjects are unsupported");Ok(m)
}
pub fn render_eml(stored:&StoredMessage)->Result<String>{
    let m=&stored.message;m.validate()?;
    ensure!((0..=253_402_300_799).contains(&stored.updated_at),"invalid date");
    let time=UNIX_EPOCH.checked_add(Duration::from_secs(u64::try_from(stored.updated_at)?)).context("invalid date")?;
    // httpdate produces English weekday/month names; RFC 5322 uses numeric UTC offset.
    let date=httpdate::fmt_http_date(time).replace("GMT","+0000");
    let body=m.body.replace("\r\n","\n");
    ensure!(!body.contains('\r')&&body.split('\n').all(|line|line.len()<=998),"plain mail export requires lines at most 998 bytes and no bare CR");
    Ok(format!("From: {}\r\nTo: {}\r\nSubject: {}\r\nDate: {}\r\nMessage-ID: <{}@akshaya.invalid>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{}",m.from,m.to,m.subject,date,m.id,body.replace('\n',"\r\n")))
}
pub const HELP:&str="mail put FILE.json [EXPECTED_REVISION] | import ID FILE.eml | get ID | list [all|inbox|draft|archive|trash] [OFFSET] | search WORDS | move ID FOLDER REVISION | mark ID read|unread REVISION | delete ID REVISION (trash only) | export ID FILE.eml";
pub fn command(db:&str,args:&[String])->Result<()>{
    let Some(action)=args.first().map(String::as_str) else{println!("{HELP}");return Ok(())};
    let rest=&args[1..];
    match action{"put" if (1..=2).contains(&rest.len())=>{},"get" if rest.len()==1=>{},"list" if rest.len()<=2=>{},"search" if (1..=64).contains(&rest.len())=>{},"move"|"mark" if rest.len()==3=>{},"delete"|"import"|"export" if rest.len()==2=>{},"help"|"--help"=>{println!("{HELP}");return Ok(())},_=>bail!("{HELP}")}
    let mut w=Workspace::open(db)?;
    match action{
        "put"=>{let m=serde_json::from_slice(&read_limited(&rest[0],MAX_FILE*4)?)?;let rev=rest.get(1).map(|x|x.parse()).transpose()?.unwrap_or(0);println!("{}",serde_json::to_string_pretty(&w.mail_put(&m,rev)?)?);}
        "import"=>println!("{}",serde_json::to_string_pretty(&w.mail_import(&rest[0],&rest[1])?)?),
        "get"=>println!("{}",serde_json::to_string_pretty(&w.mail_get(&rest[0])?)?),
        "list"=>println!("{}",serde_json::to_string_pretty(&w.mail_list(rest.first().map(String::as_str).unwrap_or("all"),rest.get(1).map(|x|x.parse()).transpose()?.unwrap_or(0))?)?),
        "search"=>println!("{}",serde_json::to_string_pretty(&w.mail_search(&rest.join(" "))?)?),
        "move"=>println!("{}",serde_json::to_string_pretty(&w.mail_move(&rest[0],&rest[1],rest[2].parse()?)?)?),
        "mark"=>{let read=match rest[1].as_str(){"read"=>true,"unread"=>false,_=>bail!("expected read or unread")};println!("{}",serde_json::to_string_pretty(&w.mail_mark(&rest[0],read,rest[2].parse()?)?)?);}
        "delete"=>w.mail_delete(&rest[0],rest[1].parse()?)?,
        "export"=>w.mail_export(&rest[0],&rest[1])?,
        _=>unreachable!(),
    }
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn local_mail_revision_search_and_import()->Result<()>{
        let mut w=Workspace::init(Connection::open_in_memory()?)?;
        let mut m=Message{id:"hello".into(),from:"sender@example.org".into(),to:"recipient@example.org".into(),subject:"Project plan".into(),body:"வணக்கம்\nRust search".into(),folder:"draft".into(),read:false};
        let r=w.mail_put(&m,0)?;assert_eq!(r.revision,1);
        let imported=parse_eml("copy",&render_eml(&r)?)?;assert_eq!(imported.body,m.body);assert_eq!(imported.folder,"inbox");
        assert_eq!(w.mail_search("Rust")?.len(),1);
        assert!(w.mail_delete("hello",1).is_err());
        assert_eq!(w.mail_mark("hello",true,1)?.revision,2);
        assert!(w.mail_move("hello","trash",1).is_err());
        w.mail_move("hello","trash",2)?;assert!(w.mail_search("Rust")?.is_empty());
        assert_eq!(w.mail_list("trash",0)?.len(),1);w.mail_delete("hello",3)?;
        assert!(w.mail_get("hello").is_err());
        m.subject="Bad\r\nBcc: hidden@example.org".into();assert!(w.mail_put(&m,0).is_err());
        assert!(parse_eml("x","From: a@example.org\nTo: b@example.org\nSubject: hi\nContent-Type: text/html\n\n<script>").is_err());
        w.check()?;Ok(())
    }
}
