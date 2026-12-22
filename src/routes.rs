//! Local directed routing graph, atomic operator import and bounded Dijkstra.
//! Weights are supplied distances, not estimates of speed or live traffic.
use crate::{index::Index,memory::MemoryProfile};
use anyhow::{ensure,Context,Result};
use rusqlite::{params,Connection,OptionalExtension};
use serde::{Deserialize,Serialize};
use std::{cmp::Reverse,collections::{BinaryHeap,HashMap},fs::File,io::{BufRead,BufReader,Read},path::Path};

pub const MAX_NODES:usize=20_000;
pub const MAX_EDGES:usize=80_000;
#[derive(Debug,Clone,Serialize)]
pub struct Node {pub id:i64,pub name:String,pub lat:f64,pub lon:f64}
#[derive(Deserialize)]
#[serde(tag="type",rename_all="snake_case",deny_unknown_fields)]
enum Record {
    Metadata {source_url:String,license:String,observed_at:i64},
    Node {id:i64,name:String,lat:f64,lon:f64},
    Edge {from:i64,to:i64,meters:u64},
}
#[derive(Debug,Clone,Serialize)]
pub struct GraphSource {pub source_url:String,pub license:String,pub observed_at:i64}
#[derive(Debug,Serialize)]
pub struct Route {
    pub status:&'static str,
    pub distance_meters:Option<u64>,
    pub nodes:Vec<Node>,
    pub settled:usize,
    pub source:GraphSource,
}
pub(crate) fn schema(conn:&Connection)->Result<()>{
    conn.execute_batch("CREATE TABLE IF NOT EXISTS route_source(singleton INTEGER PRIMARY KEY CHECK(singleton=1),source_url TEXT NOT NULL,license TEXT NOT NULL,observed_at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS route_nodes(id INTEGER PRIMARY KEY,name TEXT NOT NULL,lat REAL NOT NULL,lon REAL NOT NULL);
    CREATE TABLE IF NOT EXISTS route_edges(src INTEGER REFERENCES route_nodes(id),dst INTEGER REFERENCES route_nodes(id),meters INTEGER NOT NULL CHECK(meters>0),PRIMARY KEY(src,dst)) WITHOUT ROWID;")?;
    Ok(())
}
fn get_node(conn:&Connection,id:i64)->Result<Option<Node>>{
    Ok(conn.query_row("SELECT id,name,lat,lon FROM route_nodes WHERE id=?1",[id],|r|Ok(Node{id:r.get(0)?,name:r.get(1)?,lat:r.get(2)?,lon:r.get(3)?})).optional()?)
}
impl Index {
    /// Replace the entire local routing graph atomically. Nodes must precede edges.
    pub fn import_routes(&mut self,path:impl AsRef<Path>)->Result<(usize,usize)>{
        let mut reader=BufReader::with_capacity(8192,File::open(path)?);
        let tx=self.conn.transaction()?;
        tx.execute_batch("DELETE FROM route_edges; DELETE FROM route_nodes; DELETE FROM route_source;")?;
        let(mut nodes,mut edges)=(0,0);
        let mut metadata=false;
        let mut line=Vec::new();
        loop{
            line.clear();
            if reader.by_ref().take(4097).read_until(b'\n',&mut line)?==0 {break;}
            ensure!(line.len()<=4096,"Route line exceeds 4096 bytes");
            let record:Record=serde_json::from_slice(&line).context("Invalid route record")?;
            match record{
                Record::Metadata{source_url,license,observed_at}=>{
                    ensure!(!metadata && nodes==0 && edges==0 && crate::reference::valid_source(&source_url) && !license.trim().is_empty() && license.len()<=128 && observed_at>=0,"A valid graph metadata record must come first");
                    tx.execute("INSERT INTO route_source(singleton,source_url,license,observed_at) VALUES(1,?1,?2,?3)",params![source_url,license,observed_at])?;
                    metadata=true;
                }
                Record::Node{id,name,lat,lon}=>{
                    ensure!(metadata && edges==0 && nodes<MAX_NODES && id>0 && !name.trim().is_empty() && name.len()<=256 && (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon),"Invalid node or node budget exhausted; nodes must precede edges");
                    tx.execute("INSERT INTO route_nodes(id,name,lat,lon) VALUES(?1,?2,?3,?4)",params![id,name,lat,lon])?;
                    nodes+=1;
                }
                Record::Edge{from,to,meters}=>{
                    ensure!(edges<MAX_EDGES && from!=to && (1..=10_000_000).contains(&meters),"Invalid edge or edge budget exhausted");
                    tx.execute("INSERT INTO route_edges(src,dst,meters) VALUES(?1,?2,?3)",params![from,to,meters as i64])?;
                    edges+=1;
                }
            }
        }
        ensure!(metadata && nodes>0,"Missing graph metadata or empty graph");
        tx.commit()?;
        Ok((nodes,edges))
    }
    pub fn route_counts(&self)->Result<(usize,usize)>{
        Ok((self.conn.query_row("SELECT count(*) FROM route_nodes",[],|r|r.get(0))?,self.conn.query_row("SELECT count(*) FROM route_edges",[],|r|r.get(0))?))
    }
    pub fn route_nodes(&self,query:&str)->Result<Vec<Node>>{
        ensure!(query.len()<=256,"Node query too long");
        let mut stmt=self.conn.prepare_cached("SELECT id,name,lat,lon FROM route_nodes WHERE instr(lower(name),lower(?1))>0 OR ?1='' ORDER BY id LIMIT 30")?;
        let rows=stmt.query_map([query],|r|Ok(Node{id:r.get(0)?,name:r.get(1)?,lat:r.get(2)?,lon:r.get(3)?}))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn route_source(&self)->Result<Option<GraphSource>>{
        Ok(self.conn.query_row("SELECT source_url,license,observed_at FROM route_source WHERE singleton=1",[],|r|Ok(GraphSource{source_url:r.get(0)?,license:r.get(1)?,observed_at:r.get(2)?})).optional()?)
    }
    pub fn route(&self,from:i64,to:i64)->Result<Route>{
        ensure!(get_node(&self.conn,from)?.is_some() && get_node(&self.conn,to)?.is_some(),"Unknown route node");
        let source=self.route_source()?.context("Missing route graph metadata")?;
        let budget=match self.memory_profile(){MemoryProfile::Ultra=>2048,MemoryProfile::Low=>8192,MemoryProfile::Balanced=>MAX_NODES};
        let mut dist=HashMap::new();
        let mut parent=HashMap::new();
        let mut heap=BinaryHeap::new();
        dist.insert(from,0u64);
        heap.push(Reverse((0u64,from)));
        let mut settled=0;
        let mut stmt=self.conn.prepare_cached("SELECT dst,meters FROM route_edges WHERE src=?1")?;
        while let Some(Reverse((d,node)))=heap.pop(){
            if dist.get(&node)!=Some(&d){continue}
            if settled>=budget {return Ok(Route{status:"budget_exhausted",distance_meters:None,nodes:vec![],settled,source})}
            settled+=1;
            if node==to {
                let mut ids=vec![to];
                let mut current=to;
                while current!=from {
                    current=*parent.get(&current).context("Broken route predecessor")?;
                    ids.push(current);
                    if ids.len()>512 {
                        return Ok(Route{status:"path_too_long",distance_meters:Some(d),nodes:vec![],settled,source})
                    }
                }
                let nodes=ids.into_iter().rev().map(|id|get_node(&self.conn,id)?.context("Missing route node")).collect::<Result<Vec<_>>>()?;
                return Ok(Route{status:"found",distance_meters:Some(d),nodes,settled,source})
            }
            let mut rows=stmt.query([node])?;
            while let Some(row)=rows.next()?{
                let next:i64=row.get(0)?;
                let weight:i64=row.get(1)?;
                let cost=d.checked_add(u64::try_from(weight)?).context("Route distance overflow")?;
                if dist.get(&next).map_or(true,|old|cost<*old){
                    // Enforce a discovered-node cap as well as the settled-node cap.
                    if !dist.contains_key(&next) && dist.len()>=budget {
                        return Ok(Route{status:"budget_exhausted",distance_meters:None,nodes:vec![],settled,source})
                    }
                    dist.insert(next,cost);
                    parent.insert(next,node);
                    heap.push(Reverse((cost,next)));
                }
            }
        }
        Ok(Route{status:"unreachable",distance_meters:None,nodes:vec![],settled,source})
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn directed_dijkstra()->Result<()>{
        let mut i=Index::open(":memory:")?;
        assert_eq!(i.import_routes(concat!(env!("CARGO_MANIFEST_DIR"),"/examples/roads.jsonl"))?,(4,4));
        let r=i.route(1,3)?;
        assert_eq!(r.distance_meters,Some(300));
        assert_eq!(r.source.license,"CC0-1.0 (fictional demo data)");
        assert_eq!(r.nodes.iter().map(|n|n.id).collect::<Vec<_>>(),vec![1,2,3]);
        assert_eq!(i.route(3,1)?.status,"unreachable");
        assert_eq!(i.route(2,2)?.distance_meters,Some(0));
        assert!(i.route(1,99).is_err());
        assert_eq!(i.route_nodes("Park")?.len(),1);
        let file=std::env::temp_dir().join(format!("akshaya-invalid-routes-{}-{}.jsonl",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()));
        std::fs::write(&file,r#"{"type":"metadata","source_url":"https://example.org/other","license":"CC0","observed_at":200}
{"type":"node","id":1,"name":"Bad","lat":0,"lon":0}
{"type":"edge","from":1,"to":99,"meters":1}
"#)?;
        let invalid=i.import_routes(&file);
        std::fs::remove_file(file)?;
        assert!(invalid.is_err());
        assert_eq!(i.route_counts()?,(4,4));
        Ok(())
    }
}
