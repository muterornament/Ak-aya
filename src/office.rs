//! Local structured documents, spreadsheets and slide decks. No script execution.
use crate::{sheet,workspace::{now,Workspace,read_limited,write_new,valid_id}};
use anyhow::{bail,ensure,Context,Result};
use rusqlite::{params,Connection,OptionalExtension,TransactionBehavior};
use serde::{Deserialize,Serialize};
use std::path::Path;

const MAX_CONTENT:usize=256*1024;
const MAX_ITEMS:i64=2_000;
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub enum Content{
    Document{paragraphs:Vec<String>},
    Spreadsheet{cells:Vec<Vec<String>>},
    Presentation{slides:Vec<Slide>},
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slide{pub title:String,pub bullets:Vec<String>}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeItem{pub id:String,pub title:String,pub content:Content}
#[derive(Clone,Debug,Serialize)]
pub struct StoredOffice{pub item:OfficeItem,pub revision:i64,pub updated_at:i64}
#[derive(Debug,Serialize)]
pub struct OfficeSummary{pub id:String,pub kind:String,pub title:String,pub revision:i64,pub updated_at:i64}
impl Content{
    fn kind(&self)->&'static str{match self{
        Self::Document{..}=>"document",Self::Spreadsheet{..}=>"spreadsheet",Self::Presentation{..}=>"presentation"
    }}
    fn validate(&self)->Result<()>{
        match self{
            Self::Document{paragraphs}=>ensure!((1..=128).contains(&paragraphs.len()) && paragraphs.iter().all(|s|s.len()<=8192&&!s.contains('\0')),"document supports 1..128 paragraphs, 8192 bytes each"),
            Self::Spreadsheet{cells}=>sheet::validate(cells)?,
            Self::Presentation{slides}=>ensure!((1..=64).contains(&slides.len())&&slides.iter().all(|s| !s.title.trim().is_empty()&&s.title.len()<=256&&s.bullets.len()<=24&&s.bullets.iter().all(|b|b.len()<=1024&&!b.contains('\0'))),"invalid slide deck limits"),
        }
        Ok(())
    }
}
fn escape(s:&str)->String{s.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;").replace('\'',"&#39;")}
pub(crate) fn schema(conn:&Connection)->Result<()>{
    conn.execute_batch("
    CREATE TABLE IF NOT EXISTS office_items(
       id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('document','spreadsheet','presentation')),
       title TEXT NOT NULL, content TEXT NOT NULL,
       revision INTEGER NOT NULL CHECK(revision>=1),updated_at INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS office_kind_updated ON office_items(kind,updated_at);
    ")?;
    Ok(())
}
impl Workspace{
    pub fn office_put(&mut self,item:&OfficeItem,expected:i64)->Result<StoredOffice>{
        ensure!(valid_id(&item.id) && !item.title.trim().is_empty() && item.title.len()<=256 && !item.title.contains('\0'),"invalid office ID or title");
        item.content.validate()?;
        let content=serde_json::to_string(&item.content)?;
        ensure!(content.len()<=MAX_CONTENT,"office content exceeds 256 KiB");
        ensure!(expected>=0,"invalid expected revision");
        let tx=self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current:Option<i64>=tx.query_row("SELECT revision FROM office_items WHERE id=?1",[&item.id],|r|r.get(0)).optional()?;
        ensure!(current.unwrap_or(0)==expected,"revision conflict");
        if current.is_none(){ensure!(tx.query_row("SELECT count(*) FROM office_items",[],|r|r.get::<_,i64>(0))?<MAX_ITEMS,"office item limit reached")}
        let revision=expected.checked_add(1).context("revision overflow")?;
        let updated_at=now()?;
        tx.execute("INSERT INTO office_items(id,kind,title,content,revision,updated_at) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,title=excluded.title,content=excluded.content,revision=excluded.revision,updated_at=excluded.updated_at",params![item.id,item.content.kind(),item.title,content,revision,updated_at])?;
        tx.commit()?;
        Ok(StoredOffice{item:item.clone(),revision,updated_at})
    }
    pub fn office_get(&self,id:&str)->Result<StoredOffice>{
        let (title,content,revision,updated_at):(String,String,i64,i64)=self.conn.query_row("SELECT title,content,revision,updated_at FROM office_items WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?.context("office item not found")?;
        ensure!(content.len()<=MAX_CONTENT,"invalid stored office size");
        Ok(StoredOffice{item:OfficeItem{id:id.into(),title,content:serde_json::from_str(&content)?},revision,updated_at})
    }
    pub fn office_list(&self,kind:&str,offset:usize)->Result<Vec<OfficeSummary>>{
        ensure!(matches!(kind,"all"|"document"|"spreadsheet"|"presentation")&&offset<=MAX_ITEMS as usize,"invalid office filter");
        let mut stmt=self.conn.prepare("SELECT id,kind,title,revision,updated_at FROM office_items WHERE (?1='all' OR kind=?1) ORDER BY updated_at DESC,id LIMIT 50 OFFSET ?2")?;
        let rows=stmt.query_map(params![kind,offset as i64],|r|Ok(OfficeSummary{id:r.get(0)?,kind:r.get(1)?,title:r.get(2)?,revision:r.get(3)?,updated_at:r.get(4)?}))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn office_delete(&mut self,id:&str,expected:i64)->Result<()>{
        ensure!(expected>0&&self.conn.execute("DELETE FROM office_items WHERE id=?1 AND revision=?2",params![id,expected])?==1,"missing office item or revision conflict");
        Ok(())
    }
    pub fn office_export(&self,id:&str,format:&str,dest:impl AsRef<Path>)->Result<()>{
        let record=self.office_get(id)?;
        let data=render(&record.item,format)?;
        write_new(dest,data.as_bytes())
    }
}
pub fn render(item:&OfficeItem,format:&str)->Result<String>{
    item.content.validate()?;
    if format=="json"{return Ok(serde_json::to_string_pretty(item)?)}
    match (&item.content,format){
        (Content::Document{paragraphs},"txt")=>Ok(format!("{}\n\n{}\n",item.title,paragraphs.join("\n\n"))),
        (Content::Spreadsheet{cells},"csv")=>sheet::csv(cells),
        (Content::Document{paragraphs},"html")=>{
            let mut content=format!("<main><h1>{}</h1>",escape(&item.title));
            for p in paragraphs{content.push_str(&format!("<p>{}</p>",escape(p)))}
            content.push_str("</main>");
            Ok(html(&item.title,&content))
        }
        (Content::Presentation{slides},"html")=>{
            let mut content=format!("<header><h1>{}</h1></header><main class='deck'>",escape(&item.title));
            for slide in slides{
                content.push_str(&format!("<section class='slide'><h2>{}</h2><ul>",escape(&slide.title)));
                for b in &slide.bullets{content.push_str(&format!("<li>{}</li>",escape(b)))}
                content.push_str("</ul></section>");
            }
            content.push_str("</main>");
            Ok(html(&item.title,&content))
        }
        (Content::Spreadsheet{cells},"html")=>{
            let mut content=format!("<main><h1>{}</h1><table>",escape(&item.title));
            for row in sheet::values(cells)?{
                content.push_str("<tr>");
                for v in row{content.push_str(&format!("<td>{}</td>",escape(&v)))}
                content.push_str("</tr>");
            }
            content.push_str("</table></main>");
            Ok(html(&item.title,&content))
        }
        _=>bail!("unsupported export: documents txt/html/json, sheets csv/html/json, presentations html/json"),
    }
}
fn html(title:&str,body:&str)->String{
    format!("<!doctype html><html lang='en'><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'><meta http-equiv='Content-Security-Policy' content=\"default-src 'none'; style-src 'unsafe-inline'\"><title>{}</title><style>body{{font:18px/1.65 system-ui,sans-serif;background:#f2f3f0;color:#193532;margin:0;padding:2rem}}main,header{{max-width:850px;margin:auto}}main:not(.deck),.slide{{background:white;padding:2.5rem;border:1px solid #c8d0c7}}h1,h2{{line-height:1.2}}p,li,td{{white-space:pre-wrap;overflow-wrap:anywhere}}table{{border-collapse:collapse;max-width:100%}}td{{border:1px solid #c8d0c7;padding:.5rem}}.slide{{min-height:45vh;margin:1rem 0;break-after:page}}@media print{{body{{padding:0;background:white}}.slide{{border:none}}}}</style></head><body>{body}</body></html>",escape(title))
}
pub const HELP:&str="office put FILE.json [EXPECTED_REVISION] | get ID | list [all|document|spreadsheet|presentation] [OFFSET] | delete ID REVISION | export ID FORMAT DESTINATION";
pub fn command(db:&str,args:&[String])->Result<()>{
    let Some(action)=args.first().map(String::as_str)else{println!("{HELP}");return Ok(())};
    let rest=&args[1..];
    match action{"put" if (1..=2).contains(&rest.len())=>{},"get" if rest.len()==1=>{},"list" if rest.len()<=2=>{},"delete" if rest.len()==2=>{},"export" if rest.len()==3=>{},"help"|"--help"=>{println!("{HELP}");return Ok(())},_=>bail!("{HELP}")}
    let mut w=Workspace::open(db)?;
    match action{
        "put"=>{let item=serde_json::from_slice(&read_limited(&rest[0],MAX_CONTENT*2)?)?;let rev=rest.get(1).map(|x|x.parse()).transpose()?.unwrap_or(0);println!("{}",serde_json::to_string_pretty(&w.office_put(&item,rev)?)?);}
        "get"=>println!("{}",serde_json::to_string_pretty(&w.office_get(&rest[0])?)?),
        "list"=>println!("{}",serde_json::to_string_pretty(&w.office_list(rest.first().map(String::as_str).unwrap_or("all"),rest.get(1).map(|x|x.parse()).transpose()?.unwrap_or(0))?)?),
        "delete"=>w.office_delete(&rest[0],rest[1].parse()?)?,
        "export"=>w.office_export(&rest[0],&rest[1],&rest[2])?,
        _=>unreachable!()
    }
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn office_revisions_and_safe_html()->Result<()>{
        let mut w=Workspace::init(Connection::open_in_memory()?)?;
        let item=OfficeItem{id:"test-doc".into(),title:"<title>".into(),content:Content::Document{paragraphs:vec!["<script>alert(1)</script>".into()]}};
        assert_eq!(w.office_put(&item,0)?.revision,1);
        assert!(w.office_put(&item,0).is_err());
        assert_eq!(w.office_list("document",0)?.len(),1);
        let html=render(&w.office_get("test-doc")?.item,"html")?;
        assert!(html.contains("&lt;script&gt;")&&!html.contains("<script>"));
        assert!(w.office_delete("test-doc",2).is_err());
        w.office_delete("test-doc",1)?;
        assert!(w.office_get("test-doc").is_err());
        Ok(())
    }
}
