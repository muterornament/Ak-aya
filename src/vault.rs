//! Bounded streaming content-addressed local storage. No HTTP upload/download endpoints.
use crate::workspace::{now,Workspace};
use anyhow::{ensure,Context,Result};
use rusqlite::{params,Connection,OptionalExtension,TransactionBehavior};
use serde::Serialize;
use sha2::{Digest,Sha256};
use std::{fs::{self,File,OpenOptions},io::{Read,Write},path::Path};

pub const CHUNK_BYTES:usize=32*1024;
pub const MAX_FILE_BYTES:u64=32*1024*1024;
const MAX_FILES:i64=10_000;
#[derive(Debug,Serialize)]
pub struct StoredFile{
    pub id:i64,pub name:String,pub bytes:u64,pub sha256:String,pub created_at:i64,
}
pub(crate) fn schema(conn:&Connection)->Result<()>{
    conn.execute_batch("
    CREATE TABLE IF NOT EXISTS vault_objects(id INTEGER PRIMARY KEY,sha256 TEXT UNIQUE,bytes INTEGER NOT NULL DEFAULT 0);
    CREATE TABLE IF NOT EXISTS vault_chunks(object_id INTEGER NOT NULL REFERENCES vault_objects(id) ON DELETE CASCADE,seq INTEGER NOT NULL,data BLOB NOT NULL,PRIMARY KEY(object_id,seq)) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS vault_files(id INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT NOT NULL,object_id INTEGER NOT NULL REFERENCES vault_objects(id),created_at INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS vault_files_object ON vault_files(object_id);")?;
    Ok(())
}
fn file_row(r:&rusqlite::Row<'_>)->rusqlite::Result<StoredFile>{
    Ok(StoredFile{id:r.get(0)?,name:r.get(1)?,bytes:r.get(2)?,sha256:r.get(3)?,created_at:r.get(4)?})
}
impl Workspace{
    pub fn file_add(&mut self,path:impl AsRef<Path>)->Result<StoredFile>{
        let path=path.as_ref();
        let name=path.file_name().and_then(|n|n.to_str()).context("file name must be UTF-8")?.to_owned();
        ensure!(!name.is_empty() && name.len()<=255 && !name.chars().any(char::is_control),"invalid file name");
        let before=fs::metadata(path)?;
        ensure!(before.is_file() && before.len()<=MAX_FILE_BYTES,"expected a regular file <=32 MiB");
        let mut file=File::open(path)?;
        let meta=file.metadata()?;
        ensure!(meta.is_file() && meta.len()<=MAX_FILE_BYTES,"expected a regular file <=32 MiB");
        let tx=self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let count:i64=tx.query_row("SELECT count(*) FROM vault_files",[],|r|r.get(0))?;
        ensure!(count<MAX_FILES,"vault file limit reached");
        tx.execute("INSERT INTO vault_objects DEFAULT VALUES",[])?;
        let provisional=tx.last_insert_rowid();
        let mut buffer=[0u8;CHUNK_BYTES];
        let mut digest=Sha256::new();
        let mut total=0u64;
        let mut seq=0i64;
        {
            let mut insert=tx.prepare("INSERT INTO vault_chunks(object_id,seq,data) VALUES(?1,?2,?3)")?;
            loop{
                // Fill each chunk before inserting, even when the OS returns short reads.
                let mut used=0;
                while used<buffer.len(){
                    let n=file.read(&mut buffer[used..])?;
                    if n==0{break;}
                    used+=n;
                }
                if used==0{break;}
                total+=used as u64;
                ensure!(total<=MAX_FILE_BYTES,"file exceeds size limit");
                digest.update(&buffer[..used]);
                insert.execute(params![provisional,seq,&buffer[..used]])?;
                seq+=1;
                if used<buffer.len(){break;}
            }
        }
        let sha256=format!("{:x}",digest.finalize());
        let existing:Option<i64>=tx.query_row("SELECT id FROM vault_objects WHERE sha256=?1",[&sha256],|r|r.get(0)).optional()?;
        let object=if let Some(id)=existing{
            tx.execute("DELETE FROM vault_objects WHERE id=?1",[provisional])?;
            id
        }else{
            tx.execute("UPDATE vault_objects SET sha256=?1,bytes=?2 WHERE id=?3",params![sha256,total as i64,provisional])?;
            provisional
        };
        let created_at=now()?;
        tx.execute("INSERT INTO vault_files(name,object_id,created_at) VALUES(?1,?2,?3)",params![name,object,created_at])?;
        let id=tx.last_insert_rowid();
        tx.commit()?;
        Ok(StoredFile{id,name,bytes:total,sha256,created_at})
    }
    pub fn file_list(&self,offset:usize)->Result<Vec<StoredFile>>{
        ensure!(offset<=MAX_FILES as usize,"invalid file offset");
        let mut stmt=self.conn.prepare("SELECT f.id,f.name,o.bytes,o.sha256,f.created_at FROM vault_files f JOIN vault_objects o ON f.object_id=o.id ORDER BY f.id DESC LIMIT 100 OFFSET ?1")?;
        let rows=stmt.query_map([offset as i64],file_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    fn stream_file(&self,id:i64,mut output:impl Write)->Result<()>{
        // Begin a read transaction so metadata and chunks share a consistent snapshot.
        let tx=self.conn.unchecked_transaction()?;
        let (object,expected_bytes,expected_hash):(i64,u64,String)=tx.query_row("SELECT o.id,o.bytes,o.sha256 FROM vault_files f JOIN vault_objects o ON f.object_id=o.id WHERE f.id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.context("file not found")?;
        ensure!(expected_bytes<=MAX_FILE_BYTES,"invalid stored size");
        let mut stmt=tx.prepare("SELECT seq,length(data),data FROM vault_chunks WHERE object_id=?1 ORDER BY seq")?;
        let mut rows=stmt.query([object])?;
        let mut digest=Sha256::new();
        let mut size=0u64;
        let mut seq=0i64;
        while let Some(row)=rows.next()?{
            let stored_seq:i64=row.get(0)?;
            let len:i64=row.get(1)?;
            ensure!((1..=CHUNK_BYTES as i64).contains(&len),"invalid chunk size");
            let data:Vec<u8>=row.get(2)?;
            ensure!(stored_seq==seq && !data.is_empty() && data.len()<=CHUNK_BYTES,"invalid chunk sequence or size");
            size+=data.len() as u64;
            ensure!(size<=expected_bytes,"stored content exceeds declared size");
            digest.update(&data);
            output.write_all(&data)?;
            seq+=1;
        }
        ensure!(size==expected_bytes && format!("{:x}",digest.finalize())==expected_hash,"file checksum mismatch");
        drop(rows);drop(stmt);tx.commit()?;
        Ok(())
    }
    pub fn file_verify(&self,id:i64)->Result<()>{self.stream_file(id,std::io::sink())}
    pub fn file_get(&self,id:i64,destination:impl AsRef<Path>)->Result<()>{
        let destination=destination.as_ref();
        let mut opt=OpenOptions::new();opt.write(true).create_new(true);
        #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;opt.mode(0o600);}
        let mut file=opt.open(destination)?;
        let result=self.stream_file(id,&mut file).and_then(|_|{file.sync_all()?;Ok(())});
        drop(file);
        if result.is_err(){fs::remove_file(destination).context("could not remove incomplete export")?;}
        result
    }
    pub fn file_remove(&mut self,id:i64)->Result<()>{
        let tx=self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let object:i64=tx.query_row("SELECT object_id FROM vault_files WHERE id=?1",[id],|r|r.get(0)).optional()?.context("file not found")?;
        tx.execute("DELETE FROM vault_files WHERE id=?1",[id])?;
        tx.execute("DELETE FROM vault_objects WHERE id=?1 AND NOT EXISTS (SELECT 1 FROM vault_files WHERE object_id=?1)",[object])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn streaming_dedup_and_export()->Result<()>{
        let dir=std::env::temp_dir().join(format!("akshaya-vault-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()));
        fs::create_dir(&dir)?;
        let result=(||->Result<()>{
            let mut w=Workspace::open(dir.join("workspace.sqlite"))?;
            assert!(crate::index::Index::open(dir.join("workspace.sqlite")).is_err());
            let search_db=dir.join("search.sqlite");
            drop(crate::index::Index::open(&search_db)?);
            assert!(Workspace::open(&search_db).is_err());
            let source=dir.join("source.bin");let restored=dir.join("restored.bin");
            let data=vec![37u8;CHUNK_BYTES*2+13];fs::write(&source,&data)?;
            let a=w.file_add(&source)?;let b=w.file_add(&source)?;
            assert_eq!(a.sha256,b.sha256);assert_ne!(a.id,b.id);
            assert_eq!(w.conn.query_row("SELECT count(*) FROM vault_objects",[],|r|r.get::<_,i64>(0))?,1);
            w.file_verify(a.id)?;
            w.file_get(a.id,&restored)?;assert_eq!(fs::read(&restored)?,data);
            assert!(w.file_get(a.id,&restored).is_err());
            w.file_remove(a.id)?;w.file_verify(b.id)?;
            w.file_remove(b.id)?;
            assert_eq!(w.conn.query_row("SELECT count(*) FROM vault_chunks",[],|r|r.get::<_,i64>(0))?,0);
            w.check()?;
            Ok(())
        })();
        fs::remove_dir_all(dir)?;
        result
    }
}
