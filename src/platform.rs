//! Shared discovery contract and server-rendered ecosystem portal.
use crate::{index::Index,reference,tools,web::escape};
use anyhow::Result;
use serde::Serialize;
use serde_json::{json,Value};

#[derive(Serialize)]
pub struct Service {
    pub id:&'static str,
    pub name:&'static str,
    pub state:&'static str,
    pub path:Option<&'static str>,
    pub api:Option<&'static str>,
    pub command:Option<&'static str>,
    pub description:&'static str,
}
macro_rules! service {
    ($id:literal,$name:literal,$state:literal,$path:literal,$api:literal,$desc:literal) => {
        Service{id:$id,name:$name,state:$state,path:Some($path),api:Some($api),command:None,description:$desc}
    };
    ($id:literal,$name:literal,$desc:literal) => {
        Service{id:$id,name:$name,state:"planned",path:None,api:None,command:None,description:$desc}
    }
}
macro_rules! private_service {
    ($id:literal,$name:literal,$command:literal,$desc:literal) => {
        Service{id:$id,name:$name,state:"private-cli",path:None,api:None,command:Some($command),description:$desc}
    }
}
pub const SERVICES:&[Service]=&[
    service!("web","Web search","local","/","/api/v1/search","Independent crawler, full-text index and ranking."),
    service!("images","Image search","local","/search?tab=images","/api/v1/search?tab=images","Indexed image metadata and size filters."),
    service!("videos","Video search","local","/search?tab=videos","/api/v1/search?tab=videos","Indexed video metadata."),
    service!("news","News reader","imported","/reference?kind=news","/api/v1/reference?kind=news","Licensed RSS/Atom snapshots, not live news or publisher verification."),
    service!("places","Places","imported","/places","/api/v1/local","Imported businesses and distance search."),
    service!("routes","Directions","imported","/directions","/api/v1/route","Shortest paths on an operator-supplied directed distance graph."),
    service!("shopping","Shopping","imported","/shopping","/api/v1/shopping","Imported offers, scoped by currency; no live stock."),
    service!("dictionary","Dictionary","imported","/reference?kind=dictionary","/api/v1/reference?kind=dictionary","Source-attributed definitions."),
    service!("translation","Phrasebook","imported","/reference?kind=translation","/api/v1/reference?kind=translation","Lookup of imported bilingual phrases; no machine translation."),
    service!("knowledge","Knowledge library","imported","/reference?kind=knowledge","/api/v1/reference?kind=knowledge","Search licensed reference entries with source and license."),
    service!("scholar","Scholarly search","imported","/reference?kind=scholar","/api/v1/reference?kind=scholar","Imported research metadata, not verified academic coverage."),
    service!("tools","Utilities","local","/tools","/api/v1/tool","Offline calculation, text, date, encoding and developer tools."),
    service!("operations","Index operations","local","/index","/api/v1/index","Index inventory, resource budgets and crawl jobs."),
    service!("weather","Weather","Licensed forecast provider and timestamps required."),
    service!("finance","Finance","Historical and market data providers, never fabricated prices."),
    private_service!("mail","Mail","workspace DB mail --help","Local plain-text mailbox, drafts and EML import/export. SMTP/IMAP and delivery are planned."),
    private_service!("reading","Reading list","workspace DB desktop","Save and search offline text snapshots in Antarikṣa Reader."),
    private_service!("notes","Notes","workspace DB put FILE.json","Searchable local notes with revision checks."),
    private_service!("tasks","Tasks","workspace DB list task","Local tasks and due dates; no account or sync."),
    private_service!("calendar","Calendar","workspace DB agenda START_UNIX END_UNIX","Local events and due tasks; CalDAV and reminders are planned."),
    private_service!("contacts","Contacts","workspace DB list contact","Private local contact records; federation planned."),
    private_service!("drive","File storage","workspace DB file-add PATH","SHA-256 deduplicated local file storage; sharing and synchronization planned."),
    private_service!("documents","Office documents","workspace DB office --help","Structured documents, spreadsheets and slide decks with local exports; no office format compatibility yet."),
    private_service!("sheets","Spreadsheets","workspace DB office list spreadsheet","Bounded formula engine and CSV export."),
    private_service!("slides","Presentations","workspace DB office list presentation","Structured slide decks with static HTML export."),
    service!("identity","Identity and accounts","Self-hosted authentication, opt-in sync and recovery."),
    service!("media","Media hosting","Licensed publishing, transcoding and moderation."),
    service!("maps","Interactive maps","Licensed vector tiles, spatial index and offline rendering."),
    service!("translate-model","Machine translation","Optional on-device models and language evaluation."),
    service!("ai","Grounded AI","Opt-in model adapters, citations, and resource budgets."),
    service!("cloud","Cloud and developer services","Isolated execution, deployment, monitoring and quotas."),
];

pub fn manifest()->Value {
    json!({"name":"Akṣaya","version":env!("CARGO_PKG_VERSION"),"api_version":"v1","services":SERVICES,"tools":tools::TOOLS,"privacy":"No server-side query history; imported data remain local; no automatic provider requests"})
}
fn page(title:&str,body:&str)->String{
    format!("<!doctype html><html lang='en'><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'><title>{title} · Akṣaya</title><link rel='stylesheet' href='/style.css'></head><body><header><a class='brand' href='/'>Akṣaya</a><a href='/services'>All services</a></header><main><h1>{title}</h1>{body}</main><footer>Akṣaya · independent, local-first web services</footer></body></html>")
}
pub fn directory(index:&Index)->Result<String>{
    let (nodes,edges)=index.route_counts()?;
    let mut body=format!("<p class='summary'>{} indexed pages · {} reference entries · {nodes} route nodes · {edges} directed edges</p><div class='service-grid'>",index.count()?,index.reference_count("")?);
    for s in SERVICES.iter().filter(|s|s.path.is_some()){
        body.push_str(&format!("<article class='service-card'><p class='summary'>{}</p><h2><a href='{}'>{}</a></h2><p>{}</p></article>",s.state,escape(s.path.unwrap_or("/")),escape(s.name),escape(s.description)));
    }
    body.push_str("</div><section><h2>Private workspace</h2><p>Local command-line tools use a separate, unencrypted database; no personal data are exposed by this site.</p><ul>");
    for s in SERVICES.iter().filter(|s|s.command.is_some()){
        body.push_str(&format!("<li><strong>{}</strong> — {} <code>{}</code></li>",escape(s.name),escape(s.description),escape(s.command.unwrap_or(""))));
    }
    body.push_str("</ul></section><details><summary>Development roadmap</summary><ul>");
    for s in SERVICES.iter().filter(|s|s.path.is_none() && s.command.is_none()){
        body.push_str(&format!("<li><strong>{}</strong> — {}</li>",escape(s.name),escape(s.description)));
    }
    body.push_str("</ul></details><p><a href='/api/v1/services'>JSON service manifest</a></p>");
    Ok(page("Akṣaya services",&body))
}
pub fn tool_page(id:&str,input:&str,submitted:bool)->String {
    let selected=tools::TOOLS.iter().find(|t|t.id==id).unwrap_or(&tools::TOOLS[0]);
    let mut body=String::from("<p>Built-in, offline tools. Values sent by this web form appear in the browser URL; use the CLI for private input.</p><form method='get' action='/tools' class='stack-form'><label for='tool'>Tool</label><select name='tool' id='tool'>");
    for t in tools::TOOLS{
        body.push_str(&format!("<option value='{}' {}>{}</option>",t.id,if t.id==selected.id{"selected"}else{""},escape(t.name)));
    }
    body.push_str(&format!("</select><label for='input'>Input</label><textarea id='input' name='input' rows='5' maxlength='2048'>{}</textarea><button name='run' value='1'>Run</button></form><p class='summary'>Example: <code>{}</code></p>",escape(input),escape(selected.example)));
    if submitted{
        match tools::run(selected.id,input){
            Ok(result)=>body.push_str(&format!("<section class='utility'><h2>Output</h2><pre>{}</pre></section>",escape(&result.output))),
            Err(e)=>body.push_str(&format!("<p role='alert'>{}</p>",escape(&e.to_string()))),
        }
    }
    page("Utility toolkit",&body)
}
pub fn reference_page(index:&Index,kind:&str,q:&str,language:&str,target:&str)->Result<String>{
    let mut body=String::from("<p>Results come from locally imported, source-attributed records. No remote requests, automatic translation or publisher verification.</p><form method='get' action='/reference' class='stack-form'><label for='kind'>Collection</label><select id='kind' name='kind'>");
    for k in reference::KINDS{
        body.push_str(&format!("<option value='{k}' {}>{k}</option>",if *k==kind{"selected"}else{""}));
    }
    body.push_str(&format!("</select><label for='q'>Search</label><input id='q' name='q' required maxlength='512' value='{}'><label for='language'>Source language (optional)</label><input id='language' name='language' maxlength='35' placeholder='en, ta, hi' value='{}'><label for='target'>Target language (phrasebook only)</label><input id='target' name='target' maxlength='35' value='{}'><button>Search</button></form>",escape(q),escape(language),escape(target)));
    if !q.trim().is_empty(){
        match index.reference_search(kind,q,language,target,20){
            Ok(records)=>{
                body.push_str(&format!("<p class='summary'>{} matches (up to 20)</p>",records.len()));
                for r in records{
                    body.push_str(&format!("<article><h2><a href='{}' rel='noreferrer noopener'>{}</a></h2><p>{}</p><p class='summary'>Language: {} {} · License: {} · Observed Unix time: {}</p><p class='url'>{}</p></article>",escape(&r.source_url),escape(&r.title),escape(&r.text),escape(&r.language),escape(&r.target_language),escape(&r.license),r.observed_at,escape(&r.source_url)));
                }
            }
            Err(e)=>body.push_str(&format!("<p role='alert'>{}</p>",escape(&e.to_string()))),
        }
    }
    Ok(page("Reference library",&body))
}
pub fn directions_page(index:&Index,from:&str,to:&str,q:&str)->Result<String>{
    let (nodes,edges)=index.route_counts()?;
    let mut body=format!("<p>Find the shortest supplied distance in a local directed road network. Not live driving directions; no traffic, geolocation or map tiles.</p><p class='summary'>{nodes} nodes · {edges} edges</p><form method='get' action='/directions'><label>Find node <input name='q' maxlength='256' value='{}'></label><button>Find</button></form><ul>",escape(q));
    match index.route_nodes(q){
        Ok(nodes)=>for n in nodes {body.push_str(&format!("<li><strong>{}</strong> — {} ({:.5}, {:.5})</li>",n.id,escape(&n.name),n.lat,n.lon));},
        Err(e)=>body.push_str(&format!("<li>{}</li>",escape(&e.to_string()))),
    }
    body.push_str(&format!("</ul><form method='get' action='/directions'><label>From node ID <input name='from' type='number' min='1' required value='{}'></label><label>To node ID <input name='to' type='number' min='1' required value='{}'></label><button>Route</button></form>",escape(from),escape(to)));
    if !from.is_empty() || !to.is_empty(){
        let result=from.parse::<i64>().ok().zip(to.parse::<i64>().ok());
        match result.map(|(a,b)|index.route(a,b)){
            Some(Ok(r))=>{
                body.push_str(&format!("<section class='utility'><h2>{}</h2>",escape(r.status)));
                if let Some(meters)=r.distance_meters{body.push_str(&format!("<p>{meters} meters</p>"));}
                body.push_str(&format!("<p class='summary'>Graph: <a href='{}' rel='noreferrer noopener'>{}</a> · {} · Observed {}</p>",escape(&r.source.source_url),escape(&r.source.source_url),escape(&r.source.license),r.source.observed_at));
                if !r.nodes.is_empty(){
                    body.push_str("<ol>");
                    for n in r.nodes{body.push_str(&format!("<li>{} ({})</li>",escape(&n.name),n.id));}
                    body.push_str("</ol>");
                }
                body.push_str("</section>");
            }
            Some(Err(e))=>body.push_str(&format!("<p role='alert'>{}</p>",escape(&e.to_string()))),
            None=>body.push_str("<p role='alert'>Enter two valid node IDs.</p>"),
        }
    }
    Ok(page("Local directions",&body))
}
