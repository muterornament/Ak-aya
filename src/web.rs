use crate::{
    catalog::{MediaFilter, MediaHit},
    index::{Hit, Index},
    instant,
};
use anyhow::{anyhow, Result};
use serde_json::json;
use tiny_http::{Header, Method, Response, Server};
use url::{form_urlencoded, Url};
const JS: &str = include_str!("../web/search.js");

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn href(path: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        out.append_pair(k, v);
    }
    format!("{path}?{}", out.finish())
}
fn highlight(hit: &Hit) -> String {
    hit.snippet_parts
        .iter()
        .map(|p| {
            if p.matched {
                format!("<mark>{}</mark>", escape(&p.text))
            } else {
                escape(&p.text)
            }
        })
        .collect()
}
fn result_card(hit: &Hit, index: &Index, first: bool) -> Result<String> {
    let mut extra = String::new();
    if first {
        let links = index.sitelinks(&hit.url)?;
        if !links.is_empty() {
            extra.push_str("<div class='sitelinks'>");
            for link in links {
                extra.push_str(&format!(
                    "<a href='{}' rel='noreferrer noopener'>{}</a>",
                    escape(&link.url),
                    escape(&link.label)
                ));
            }
            extra.push_str("</div>");
        }
    }
    if hit.preview_available {
        extra.push_str(&format!(
            "<a class='sub' href='{}'>Indexed text preview</a>",
            escape(&href("/preview", &[("url", &hit.url)]))
        ));
    }
    Ok(format!("<article><p class='url'>{}</p><h2><a rel='noreferrer noopener' href='{}'>{}</a></h2><p>{}</p>{}<button class='save' data-save-url='{}' data-save-title='{}' type='button'>Save</button></article>",escape(&hit.url),escape(&hit.url),escape(&hit.title),highlight(hit),extra,escape(&hit.url),escape(&hit.title)))
}
fn media_card(hit: &MediaHit) -> String {
    let dimensions = hit
        .width
        .zip(hit.height)
        .map(|(w, h)| format!("{w} × {h}"))
        .unwrap_or_default();
    format!("<article class='media-card'><p class='media-kind'>{} {}</p><h2><a href='{}' rel='noreferrer noopener'>{}</a></h2><a class='sub' href='{}' rel='noreferrer noopener'>Source page</a><p class='url'>{}</p></article>",escape(&hit.kind),dimensions,escape(&hit.url),escape(&hit.label),escape(&hit.page_url),escape(&hit.page_url))
}
fn utility(query: &str) -> String {
    if let Some(a) = instant::answer(query) {
        return format!(
            "<section class='utility'><p>{}</p><h2 class='value'>{}</h2></section>",
            escape(&a.label),
            escape(&a.value)
        );
    }
    let q = query.trim().to_ascii_lowercase();
    if q == "color picker" || q == "colour picker" {
        return "<section class='utility'><h2>Color picker</h2><input id='color-picker' type='color' value='#226d54' aria-label='Pick a color'><output id='color-value'>#226D54</output></section>".into();
    }
    let words: Vec<_> = q.split_whitespace().collect();
    let seconds = if q == "stopwatch" {
        Some(0)
    } else if q == "timer" {
        Some(60)
    } else if words.first() == Some(&"timer") && matches!(words.len(), 2 | 3) {
        words[1]
            .parse::<u32>()
            .ok()
            .and_then(|n| {
                n.checked_mul(match words.get(2).copied() {
                    Some("min" | "minute" | "minutes") => 60,
                    Some("h" | "hour" | "hours") => 3600,
                    Some("s" | "sec" | "second" | "seconds") | None => 1,
                    _ => 0,
                })
            })
            .filter(|n| (1..=86400).contains(n))
    } else {
        None
    };
    if let Some(n) = seconds {
        let mode = if n == 0 { "stopwatch" } else { "timer" };
        return format!("<section class='utility' id='clock' data-mode='{mode}' data-seconds='{n}'><h2>{mode}</h2><output id='clock-value' class='value'>00:00:00</output><div><button type='button' id='clock-toggle'>Start</button><button type='button' class='secondary' id='clock-reset'>Reset</button></div></section>");
    }
    String::new()
}
fn render(
    index: &Index,
    query: &str,
    tab: &str,
    past: &str,
    searched: bool,
    page: usize,
    media_filter: MediaFilter,
) -> Result<String> {
    let total = index.count()?;
    let processed = if matches!(past, "hour" | "day" | "week" | "month" | "year") {
        format!("{query} past:{past}")
    } else {
        query.to_owned()
    };
    let mut links = String::new();
    if searched {
        if page == 1 {
            links.push_str(&utility(query));
        }
        if matches!(tab, "images" | "videos") {
            let kind = if tab == "images" { "image" } else { "video" };
            let hits = index.media_search_filtered(&processed, kind, 30, media_filter)?;
            links.push_str(&format!("<p class='summary'>{} indexed media items · remote previews are disabled for privacy</p>",hits.len()));
            if hits.is_empty() {
                links.push_str(
                    "<p>No indexed media matches. Crawl pages containing matching media.</p>",
                );
            }
            links.push_str("<div class='media-grid'>");
            for hit in &hits {
                links.push_str(&media_card(hit));
            }
            links.push_str("</div>");
        } else {
            let result = index.search_page(&processed, 20, page, tab == "articles")?;
            let hits = &result.results;
            links.push_str(&format!(
                "<p class='summary'>{} results returned · {total} pages indexed{}</p>",
                hits.len(),
                if tab == "articles" {
                    " · self-declared article metadata, not verified news"
                } else {
                    ""
                }
            ));
            if hits.is_empty() && result.page == 1 {
                if let Some(word) = index.correction(query)? {
                    links.push_str(&format!(
                        "<p>Did you mean <a href='{}'>{}</a>?</p>",
                        escape(&href(
                            "/search",
                            &[("q", &word), ("tab", tab), ("past", past)]
                        )),
                        escape(&word)
                    ));
                }
                links.push_str(
                    "<p>No matching indexed pages. Try other words or crawl additional sites.</p>",
                );
            }
            let lower = query.to_ascii_lowercase();
            if let Some(first) = hits.first().filter(|h| {
                !h.snippet.is_empty()
                    && result.page == 1
                    && (lower.starts_with("what is ")
                        || lower.starts_with("who is ")
                        || lower.starts_with("define:"))
            }) {
                links.push_str(&format!("<section class='utility'><h2>Excerpt from an indexed source</h2><p>{}</p><a rel='noreferrer noopener' href='{}'>{}</a><p class='summary'>Extractive preview, not a verified answer.</p></section>",highlight(first),escape(&first.url),escape(&first.title)));
            }
            for (i, hit) in hits.iter().enumerate() {
                links.push_str(&result_card(hit, index, i == 0 && result.page == 1)?);
            }
            if result.window_results > 0 || result.page > 1 {
                links.push_str(
                    "<div class='pagination' role='navigation' aria-label='Result pages'>",
                );
                if result.page > 1 {
                    let prev = (result.page - 1).to_string();
                    links.push_str(&format!(
                        "<a href='{}'>Previous</a>",
                        escape(&href(
                            "/search",
                            &[("q", query), ("tab", tab), ("past", past), ("page", &prev)]
                        ))
                    ));
                }
                links.push_str(&format!(
                    "<span>Page {} · {} available in ranked window{}</span>",
                    result.page,
                    result.window_results,
                    if result.candidate_cap_reached {
                        " (bounded)"
                    } else {
                        ""
                    }
                ));
                if result.has_next {
                    let next = (result.page + 1).to_string();
                    links.push_str(&format!(
                        "<a href='{}'>Next</a>",
                        escape(&href(
                            "/search",
                            &[("q", query), ("tab", tab), ("past", past), ("page", &next)]
                        ))
                    ));
                }
                links.push_str("</div>");
            }
        }
        let prefix: String = query
            .split_whitespace()
            .next()
            .unwrap_or("")
            .chars()
            .take(3)
            .collect();
        let related = if page == 1 {
            index.suggest(&prefix, 8)?
        } else {
            Vec::new()
        };
        if !related.is_empty() {
            links.push_str("<section><h2>Related indexed terms</h2><div class='sitelinks'>");
            for term in related {
                links.push_str(&format!(
                    "<a href='{}'>{}</a>",
                    escape(&href("/search", &[("q", &term), ("tab", tab)])),
                    escape(&term)
                ));
            }
            links.push_str("</div></section>");
        }
    } else {
        links.push_str(&format!("<p class='summary'>{total} pages indexed locally</p><p>Try searching for a topic, <code>site:example.org</code>, <code>intitle:rust</code>, <code>45 * 18</code>, or <code>100 cm to m</code>.</p>"));
    }
    let tabs = [
        ("web", "Web"),
        ("images", "Images"),
        ("videos", "Videos"),
        ("articles", "Articles"),
    ]
    .iter()
    .map(|(key, label)| {
        format!(
            "<a {} href='{}'>{label}</a>",
            if key == &tab {
                "aria-current='page'"
            } else {
                ""
            },
            escape(&href(
                "/search",
                &[("q", query), ("tab", key), ("past", past)]
            ))
        )
    })
    .collect::<String>();
    let filters = [
        ("", "Any time"),
        ("hour", "Past hour"),
        ("day", "Past 24 hours"),
        ("week", "Past week"),
        ("month", "Past month"),
        ("year", "Past year"),
    ]
    .iter()
    .map(|(v, label)| {
        format!(
            "<option value='{v}' {}>{label}</option>",
            if v == &past { "selected" } else { "" }
        )
    })
    .collect::<String>();
    let media_controls = if matches!(tab, "images" | "videos") {
        let options = ["Any aspect", "Wide", "Square-ish", "Tall"]
            .iter()
            .enumerate()
            .map(|(i, label)| {
                format!(
                    "<option value='{i}' {}>{label}</option>",
                    if i == media_filter.aspect as usize {
                        "selected"
                    } else {
                        ""
                    }
                )
            })
            .collect::<String>();
        format!("<div class='filters'><label>Min width <input name='min_width' type='number' min='0' max='16384' value='{}'></label><label>Min height <input name='min_height' type='number' min='0' max='16384' value='{}'></label><label>Aspect <select name='aspect'>{options}</select></label></div>", media_filter.min_width, media_filter.min_height)
    } else {
        String::new()
    };
    Ok(format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Akṣaya Search</title><link rel="stylesheet" href="/style.css"><script defer src="/search.js"></script></head><body>
<header><a class="brand" href="/">Akṣaya</a><span>Independent search</span></header>
<main><h1>Find what matters.</h1>
<form id="search-form" action="/search" method="get"><input id="query" list="suggestions" autofocus name="q" value="{}" maxlength="512" placeholder="Search the independent index" aria-label="Search query" required autocomplete="off"><datalist id="suggestions"></datalist><input type="hidden" name="tab" value="{}"><button>Search</button>
<div class="filters"><label for="past">Indexed time</label><select name="past" id="past">{filters}</select></div>{media_controls}</form>
<nav aria-label="Search categories">{tabs}<a href="/places">Places</a><a href="/shopping">Shopping</a><a href="/index">Index</a><a href="/services">All services</a></nav>{links}
<details><summary>Private local history &amp; saved pages</summary><label><input type="checkbox" id="remember"> Enable local history and saved pages on this browser</label><button class="secondary" id="clear-local" type="button">Clear local data</button><h3>Saved pages</h3><ul id="saved"></ul><h3>History</h3><ul id="history"></ul></details>
</main><footer>Akṣaya Search · Open-source · No server-side query history</footer></body></html>"#,
        escape(query),
        escape(tab)
    ))
}
const CSS: &str = r#".service-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(205px,1fr));gap:12px;margin:20px 0}.service-card{border:1px solid var(--border);padding:16px;border-radius:10px}.stack-form{display:grid;grid-template-columns:1fr;gap:8px;max-width:600px}.stack-form textarea{resize:vertical;border:1px solid var(--border);border-radius:6px;padding:12px;font:inherit;background:transparent;color:inherit}.stack-form label{font-size:14px;color:var(--muted)}pre{white-space:pre-wrap;overflow-wrap:anywhere} :root{color-scheme:light dark;--paper:#f7f7f3;--ink:#172420;--muted:#526660;--accent:#226d54;--border:#c8d5cb;--panel:#e9eee6}*{box-sizing:border-box}body{margin:0;background:var(--paper);color:var(--ink);font:16px/1.55 system-ui,sans-serif}header{padding:18px max(5vw,20px);border-bottom:1px solid var(--border);display:flex;justify-content:space-between;align-items:center}.brand{font-weight:750;font-size:22px;color:var(--ink);text-decoration:none;letter-spacing:-.6px}header span,.summary,.url,footer{color:var(--muted);font-size:13px}main{max-width:900px;margin:48px auto;padding:0 24px}h1{font-size:clamp(30px,5vw,48px);letter-spacing:-1.5px;margin:0 0 18px}form{display:flex;gap:8px;flex-wrap:wrap}#query{min-width:200px;flex:1;border:1px solid var(--border);border-radius:8px;padding:14px;font:inherit;color:var(--ink);background:transparent}button{background:var(--accent);color:white;border:0;border-radius:8px;padding:12px 18px;font:inherit;cursor:pointer}.secondary,.save{background:transparent;color:var(--accent);border:1px solid var(--border);padding:5px 10px;font-size:13px}.filters{width:100%;display:flex;flex-wrap:wrap;gap:10px;align-items:center;font-size:13px;color:var(--muted)}input:not([type=checkbox]):not([type=color]){max-width:100%;padding:8px;border:1px solid var(--border);border-radius:5px;background:transparent;color:inherit;font:inherit}input[type=number]{width:110px}select{border:1px solid var(--border);padding:6px;border-radius:5px}nav{display:flex;flex-wrap:wrap;gap:20px;margin-top:15px;border-bottom:1px solid var(--border)}nav a{padding:8px 0;text-decoration:none;color:var(--muted)}nav a[aria-current]{border-bottom:3px solid var(--accent);font-weight:bold;color:var(--accent)}article{padding:15px 0;border-bottom:1px solid var(--border);overflow-wrap:anywhere}article p{margin:5px 0}h2{font-size:20px;line-height:1.35;margin:5px 0}a{color:var(--accent)}h2 a{text-decoration:none}h2 a:hover{text-decoration:underline}.media-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:14px}.media-card,.utility,details{border:1px solid var(--border);border-radius:8px;padding:16px;margin:16px 0}.media-kind{font-size:12px;text-transform:uppercase;color:var(--muted);letter-spacing:.5px}.pagination{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;padding:18px 0;color:var(--muted);font-size:14px}.pagination a{border:1px solid var(--border);padding:8px 14px;border-radius:7px;text-decoration:none}.sitelinks{display:flex;gap:12px;flex-wrap:wrap;margin:8px 0}.sub{display:inline-block;font-size:13px;margin-right:10px}.value{font-size:34px;font-weight:bold;display:block;margin:12px 0}.utility{background:var(--panel)}mark{color:inherit;background:transparent;font-weight:700}footer{max-width:900px;margin:40px auto;padding:0 24px}a:focus-visible,button:focus-visible,input:focus-visible{outline:2px solid var(--accent);outline-offset:3px}@media(prefers-color-scheme:dark){:root{--paper:#111915;--ink:#e1eee6;--muted:#9bad9f;--accent:#78c4a6;--border:#34463b;--panel:#1c2c24}button{color:#102218}}"#;
pub fn serve(index: Index, address: &str) -> Result<()> {
    let server = Server::http(address).map_err(|e| anyhow!("{e}"))?;
    println!("Akṣaya Search listening at http://{}", server.server_addr());
    for request in server.incoming_requests() {
        let (status, mime, body) = match handle(&index, request.url(), request.method()) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("search request failed: {e}");
                (
                    500,
                    "text/plain; charset=utf-8",
                    "Internal search error".into(),
                )
            }
        };
        let response=Response::from_string(body).with_status_code(status)
            .with_header(Header::from_bytes("Content-Type",mime).unwrap())
            .with_header(Header::from_bytes("Content-Security-Policy","default-src 'none'; style-src 'self'; script-src 'self'; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'").unwrap())
            .with_header(Header::from_bytes("X-Content-Type-Options","nosniff").unwrap())
            .with_header(Header::from_bytes("Referrer-Policy","no-referrer").unwrap())
            .with_header(Header::from_bytes("Cache-Control","no-store").unwrap());
        let _ = request.respond(response);
    }
    Ok(())
}
fn handle(index: &Index, target: &str, method: &Method) -> Result<(u16, &'static str, String)> {
    const HTML: &str = "text/html; charset=utf-8";
    const JSON: &str = "application/json; charset=utf-8";
    const TEXT: &str = "text/plain; charset=utf-8";
    if method != &Method::Get {
        return Ok((405, TEXT, "GET only".into()));
    }
    if target.len() > 4096 || !target.starts_with('/') || target.starts_with("//") {
        return Ok((400, TEXT, "Invalid request".into()));
    }
    let url = Url::parse(&format!("http://localhost{target}"))?;
    let param = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default()
    };
    let q = param("q");
    let given_tab = param("tab");
    let tab = if matches!(given_tab.as_str(), "images" | "videos" | "articles") {
        given_tab.as_str()
    } else {
        "web"
    };
    let past = param("past");
    let page = param("page").parse::<usize>().unwrap_or(1).clamp(1, 250);
    if q.chars().count() > 512 {
        return Ok((400, TEXT, "Query too long".into()));
    }
    let limit = crate::policy::result_limit(param("limit").parse::<u64>().unwrap_or(20)) as usize;
    let processed = if matches!(past.as_str(), "hour" | "day" | "week" | "month" | "year") {
        format!("{q} past:{past}")
    } else {
        q.clone()
    };
    let numeric_filter = |key: &str, max: u32| -> Option<u32> {
        let value = param(key);
        if value.is_empty() {
            Some(0)
        } else {
            value.parse::<u32>().ok().filter(|x| *x <= max)
        }
    };
    let media_filter = if matches!(tab, "images" | "videos") {
        let (Some(min_width), Some(min_height), Some(aspect)) = (
            numeric_filter("min_width", 16384),
            numeric_filter("min_height", 16384),
            numeric_filter("aspect", 3),
        ) else {
            return Ok((400, TEXT, "Invalid media filters".into()));
        };
        MediaFilter {
            min_width,
            min_height,
            aspect: aspect as u8,
        }
    } else {
        MediaFilter::default()
    };
    match url.path(){
        "/"=>Ok((200,HTML,render(index,"","web","",false,1,MediaFilter::default())?)),
        "/search"=>Ok((200,HTML,render(index,&q,tab,&past,true,page,media_filter)?)),
        "/style.css"=>Ok((200,"text/css; charset=utf-8",CSS.into())),
        "/search.js"=>Ok((200,"text/javascript; charset=utf-8",JS.into())),
        "/health"=>Ok((200,JSON,json!({"status":"ok","version":env!("CARGO_PKG_VERSION"),"indexed_pages":index.count()?}).to_string())),
        "/services"=>Ok((200,HTML,crate::platform::directory(index)?)),
        "/api/v1/services"=>Ok((200,JSON,crate::platform::manifest().to_string())),
        "/tools"=>Ok((200,HTML,crate::platform::tool_page(&param("tool"),&param("input"),param("run")=="1"))),
        "/api/v1/tool"=>match crate::tools::run(&param("tool"),&param("input")){
            Ok(output)=>Ok((200,JSON,serde_json::to_string(&output)?)),
            Err(e)=>Ok((400,JSON,json!({"error":e.to_string()}).to_string()))
        },
        "/reference"=>{
            let kind=param("kind");
            let kind=if kind.is_empty(){"knowledge"}else{&kind};
            Ok((200,HTML,crate::platform::reference_page(index,kind,&q,&param("language"),&param("target"))?))
        },
        "/api/v1/reference"=>match index.reference_search(&param("kind"),&q,&param("language"),&param("target"),limit){
            Ok(hits)=>Ok((200,JSON,json!({"source":"operator-imported reference data","results":hits}).to_string())),
            Err(e)=>Ok((400,JSON,json!({"error":e.to_string()}).to_string()))
        },
        "/directions"=>Ok((200,HTML,crate::platform::directions_page(index,&param("from"),&param("to"),&q)?)),
        "/api/v1/route-nodes"=>match index.route_nodes(&q){
            Ok(nodes)=>Ok((200,JSON,json!({"nodes":nodes}).to_string())),
            Err(e)=>Ok((400,JSON,json!({"error":e.to_string()}).to_string()))
        },
        "/api/v1/route"=>{
            let (Ok(from),Ok(to))=(param("from").parse::<i64>(),param("to").parse::<i64>()) else {
                return Ok((400,JSON,json!({"error":"from and to node IDs required"}).to_string()));
            };
            match index.route(from,to){
                Ok(route)=>Ok((200,JSON,serde_json::to_string(&route)?)),
                Err(e)=>Ok((400,JSON,json!({"error":e.to_string()}).to_string()))
            }
        },
        "/index"=>Ok((200,HTML,crate::portal::dashboard(index)?)),
        "/api/v1/index"=>Ok((200,JSON,crate::portal::summary(index)?.to_string())),
        "/places"|"/shopping"=>Ok((200,HTML,crate::portal::listings(index,url.path(),&q,&param)?)),
        "/api/v1/suggest"=>Ok((200,JSON,json!({"suggestions":index.suggest(&q,10)?}).to_string())),
        "/api/v1/instant"=>Ok((200,JSON,json!({"answer":instant::answer(&q)}).to_string())),
        "/api/v1/local"=>{
            let (Ok(lat),Ok(lon),Ok(radius))=(param("lat").parse(),param("lon").parse(),param("radius_km").parse()) else {
                return Ok((400,JSON,json!({"error":"lat, lon and radius_km required"}).to_string()));
            };
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) ||
                !(0.01..=500.0).contains(&radius) || crate::query::parse(&q).expression.is_empty() || crate::query::parse(&q).url_contains.is_some() {
                return Ok((400,JSON,json!({"error":"invalid local query"}).to_string()));
            }
            Ok((200,JSON,json!({"results":index.local_search(&q,lat,lon,radius,limit)?,"source":"imported listings"}).to_string()))
        },
        "/api/v1/shopping"=>{
            let currency=param("currency");
            if currency.len()!=3 || !currency.bytes().all(|c|c.is_ascii_uppercase()) || crate::query::parse(&q).expression.is_empty() || crate::query::parse(&q).url_contains.is_some() {
                return Ok((400,JSON,json!({"error":"search term and uppercase currency code required"}).to_string()));
            }
            Ok((200,JSON,json!({"results":index.shopping_search(&q,&currency,param("sort")=="price",limit)?,"source":"imported listings; not live quotes"}).to_string()))
        },
        "/api/v1/search"=>{
            if matches!(tab,"images"|"videos") {
                let kind=if tab=="images"{"image"}else{"video"};
                let results=index.media_search_filtered(&processed,kind,limit,media_filter)?;
                return Ok((200,JSON,json!({"query":q,"tab":tab,"results":results,"correction":null,"indexed_pages":index.count()?}).to_string()));
            }
            let page=index.search_page(&processed,limit,page,tab=="articles")?;
            let correction=if page.results.is_empty() && page.page==1 {index.correction(&q)?} else {None};
            Ok((200,JSON,json!({"query":q,"tab":tab,"results":page.results,"correction":correction,
                "indexed_pages":index.count()?,"page":page.page,"per_page":page.per_page,
                "window_results":page.window_results,"has_next":page.has_next,"candidate_cap_reached":page.candidate_cap_reached}).to_string()))
        },
        "/preview"=>match index.preview(&param("url"))?{
            Some(p)=>Ok((200,HTML,format!("<!doctype html><html lang='en'><meta charset='utf-8'><link rel='stylesheet' href='/style.css'><main><a href='/'>Akṣaya</a><h1>{}</h1><a href='{}' rel='noreferrer noopener'>Original page</a><p>Partial indexed-text preview (up to 1,000 characters; may be outdated).</p><article>{}</article></main></html>",escape(&p.title),escape(&p.url),escape(&p.text)))),
            None=>Ok((404,TEXT,"No permitted preview available".into())),
        },
        _=>Ok((404,TEXT,"Not found".into()))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vertical_views_and_media_filters() -> Result<()> {
        let mut index = Index::open(":memory:")?;
        index.import_listings(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/listings.jsonl"
        ))?;
        let (_, _, places) = handle(
            &index,
            "/places?q=cafe&lat=11&lon=77&radius_km=2",
            &Method::Get,
        )?;
        assert!(places.contains("Demo Garden Cafe") && places.contains("0.00 km"));
        let (_, _, shopping) = handle(
            &index,
            "/shopping?q=notebook&currency=INR&sort=price",
            &Method::Get,
        )?;
        assert!(shopping.contains("Demo notebook") && shopping.contains("24900 INR"));
        let (_, _, stats) = handle(&index, "/api/v1/index", &Method::Get)?;
        let stats: serde_json::Value = serde_json::from_str(&stats)?;
        assert_eq!(stats["places"], 1);
        assert_eq!(stats["products"], 1);
        assert_eq!(stats["sqlite_cache_target_kib"], 2048);
        assert_eq!(
            handle(
                &index,
                "/api/v1/search?q=photo&tab=images&aspect=7",
                &Method::Get
            )?
            .0,
            400
        );
        let page = crate::index::Page {
            url: "https://example.org/photos".into(),
            title: "Photo".into(),
            body: "Photo gallery".into(),
            links: vec![],
        };
        index.upsert(&page)?;
        index.update_metadata(
            &page.url,
            &crate::catalog::Metadata {
                media: [
                    (Some(1200), Some(600)),
                    (Some(800), Some(800)),
                    (None, None),
                    (Some(400), Some(800)),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (width, height))| crate::catalog::Media {
                    kind: "image".into(),
                    url: format!("https://example.org/{i}.png"),
                    label: "photo gallery".into(),
                    width,
                    height,
                })
                .collect(),
                ..Default::default()
            },
        )?;
        for (filters, count) in [
            ("", 4),
            ("&aspect=1", 1),
            ("&aspect=2", 1),
            ("&aspect=3", 1),
            ("&min_width=1000", 1),
            ("&min_height=700", 2),
        ] {
            let (_, _, json) = handle(
                &index,
                &format!("/api/v1/search?q=photo&tab=images{filters}"),
                &Method::Get,
            )?;
            let results: serde_json::Value = serde_json::from_str(&json)?;
            assert_eq!(results["results"].as_array().unwrap().len(), count);
        }
        Ok(())
    }
    #[test]
    fn paginated_http_results() -> Result<()> {
        let mut index = Index::open(":memory:")?;
        for i in 0..25 {
            index.upsert(&crate::index::Page {
                url: format!("https://example.org/{i}"),
                title: format!("Rust {i}"),
                body: format!("Rust resource {i}"),
                links: vec![],
            })?;
        }
        let (code, _, body) = handle(&index, "/api/v1/search?q=rust&limit=5&page=2", &Method::Get)?;
        let json: serde_json::Value = serde_json::from_str(&body)?;
        assert_eq!(code, 200);
        assert_eq!(json["page"], 2);
        assert_eq!(json["results"].as_array().unwrap().len(), 5);
        assert_eq!(json["has_next"], true);
        assert!(handle(&index, "/search?q=rust&page=2", &Method::Get)?
            .2
            .contains("Previous"));
        assert!(handle(&index, "/search?q=rust", &Method::Get)?
            .2
            .contains("Next"));
        Ok(())
    }
    #[test]
    fn platform_services_and_routes() -> Result<()> {
        let mut index=Index::open(":memory:")?;
        index.import_references(concat!(env!("CARGO_MANIFEST_DIR"),"/examples/references.jsonl"),10)?;
        index.import_routes(concat!(env!("CARGO_MANIFEST_DIR"),"/examples/roads.jsonl"))?;
        assert!(handle(&index,"/services",&Method::Get)?.2.contains("Utility toolkit") || handle(&index,"/services",&Method::Get)?.2.contains("Utilities"));
        let manifest:serde_json::Value=serde_json::from_str(&handle(&index,"/api/v1/services",&Method::Get)?.2)?;
        assert!(manifest["services"].as_array().unwrap().iter().any(|s|s["id"]=="mail" && s["state"]=="private-cli" && s["path"].is_null() && s["api"].is_null()));
        assert!(manifest["services"].as_array().unwrap().iter().any(|s|s["id"]=="reading" && s["state"]=="private-cli" && s["path"].is_null() && s["api"].is_null()));
        for path in ["/reading", "/api/v1/reading", "/api/v1/workspace/reading"] {
            assert_eq!(handle(&index,path,&Method::Get)?.0,404);
        }
        assert_eq!(handle(&index,"/api/v1/tool?tool=base&input=FF%2016%202",&Method::Get)?.0,200);
        assert_eq!(handle(&index,"/api/v1/tool?tool=base&input=1%201%202",&Method::Get)?.0,400);
        let html=handle(&index,"/tools?tool=text&input=%3Cscript%3E&run=1",&Method::Get)?.2;
        assert!(html.contains("&lt;script&gt;") && !html.contains("<script>"));
        let reference:serde_json::Value=serde_json::from_str(&handle(&index,"/api/v1/reference?kind=translation&q=hello&language=en&target=ta",&Method::Get)?.2)?;
        assert_eq!(reference["results"][0]["text"],"வணக்கம்");
        let route:serde_json::Value=serde_json::from_str(&handle(&index,"/api/v1/route?from=1&to=3",&Method::Get)?.2)?;
        assert_eq!(route["distance_meters"],300);
        assert_eq!(handle(&index,"/api/v1/route?from=1&to=99",&Method::Get)?.0,400);
        assert_eq!(handle(&index,"/api/v1/route?from=1&to=3",&Method::Post)?.0,405);
        Ok(())
    }
    #[test]
    fn html_escapes_and_api_responds() -> Result<()> {
        let index = Index::open(":memory:")?;
        let (code, _, html) = handle(&index, "/search?q=%3Cscript%3E", &Method::Get)?;
        assert_eq!(code, 200);
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("<script>"));
        assert_eq!(
            handle(&index, "/api/v1/search?q=rust", &Method::Get)?.0,
            200
        );
        assert_eq!(handle(&index, "/health", &Method::Post)?.0, 405);
        assert!(handle(&index, "/search?q=45%20*%2018", &Method::Get)?
            .2
            .contains("810"));
        Ok(())
    }
}
