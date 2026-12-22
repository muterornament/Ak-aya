//! Import local, licensed RSS/Atom snapshots into the news reference index.
//! No remote fetching, external entities or embedded markup rendering.
use crate::{index::Index, reference::{Reference,valid_source}};
use anyhow::{ensure, Context, Result};
use roxmltree::{Document,Node};
use scraper::Html;
use sha2::{Digest,Sha256};
use std::{fs::File,io::Read,path::Path};

fn child_text(node:Node<'_, '_>,name:&str)->Option<String>{
    let element=node.children().find(|n|n.is_element() && n.tag_name().name()==name)?;
    let text=element.descendants().filter(|n|n.is_text()).filter_map(|n|n.text()).collect::<Vec<_>>().join(" ");
    Some(text.trim().to_owned()).filter(|s|!s.is_empty())
}
fn plain(s:&str,max:usize)->String{
    let fragment=Html::parse_fragment(s);
    let mut out=String::new();
    for word in fragment.root_element().text().flat_map(str::split_whitespace){
        let sep=if out.is_empty(){0}else{1};
        if out.len()+sep+word.len()>max {break;}
        if sep!=0 {out.push(' ');}
        out.push_str(word);
    }
    out
}
impl Index {
    /// A bounded snapshot import, with one atomic reference update per entry.
    /// Earlier valid entries remain committed if a later entry fails validation.
    pub fn import_feed(&self,path:impl AsRef<Path>,feed_url:&str,language:&str,license:&str,observed_at:i64)->Result<usize>{
        ensure!(valid_source(feed_url),"Feed source must be an HTTP(S) URL");
        let max=self.memory_profile().document_bytes();
        let mut xml=String::new();
        File::open(path)?.take((max+1) as u64).read_to_string(&mut xml)?;
        ensure!(xml.len()<=max,"Feed exceeds document budget");
        let doc=Document::parse(&xml).context("Invalid XML feed (DTD is not supported)")?;
        let root=doc.root_element();
        let items=match root.tag_name().name(){
            "rss"=>root.children().find(|n|n.is_element() && n.tag_name().name()=="channel").context("Missing RSS channel")?,
            "feed"=>root,
            _=>anyhow::bail!("Expected RSS or Atom"),
        };
        let mut count=0;
        for item in items.children().filter(|n|n.is_element() && matches!(n.tag_name().name(),"item"|"entry")).take(200){
            let url=if item.tag_name().name()=="entry" {
                item.children().find(|n|n.is_element() && n.tag_name().name()=="link" && matches!(n.attribute("rel"),None|Some("alternate"))).and_then(|n|n.attribute("href")).map(str::to_owned)
            }else{child_text(item,"link")};
            let Some(url)=url.filter(|s|valid_source(s)) else {continue};
            let title=plain(&child_text(item,"title").unwrap_or_default(),512);
            if title.is_empty(){continue}
            let text=plain(&child_text(item,"description").or_else(||child_text(item,"summary")).or_else(||child_text(item,"content")).unwrap_or_default(),8192);
            let text=if text.is_empty(){title.clone()}else{text};
            let id=format!("feed:{:x}",Sha256::digest(format!("{feed_url}\n{url}").as_bytes()));
            self.put_reference(&Reference{id,kind:"news".into(),title,text,language:language.into(),target_language:String::new(),source_url:url,license:license.into(),observed_at,published_at:None})?;
            count+=1;
        }
        Ok(count)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rss_and_atom_are_reusable()->Result<()> {
        let index=Index::open(":memory:")?;
        let samples=concat!(env!("CARGO_MANIFEST_DIR"),"/examples/");
        assert_eq!(index.import_feed(format!("{samples}news.xml"),"https://example.org/feed","en","CC0-1.0",100)?,1);
        assert_eq!(index.import_feed(format!("{samples}news.xml"),"https://example.org/feed","en","CC0-1.0",101)?,1);
        let result=index.reference_search("news","open","","",10)?;
        assert_eq!(result.len(),1);
        assert_eq!(result[0].observed_at,101);
        assert!(!result[0].text.contains("<b>"));
        assert_eq!(index.import_feed(format!("{samples}atom.xml"),"https://example.org/atom","en","CC0-1.0",102)?,1);
        assert_eq!(index.reference_count("news")?,2);
        Ok(())
    }
}
