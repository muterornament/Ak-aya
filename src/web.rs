use crate::index::{Hit, Index};
use anyhow::{anyhow, Result};
use serde_json::json;
use tiny_http::{Header, Method, Response, Server};
use url::Url;

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn render(query: &str, hits: &[Hit], count: usize, searched: bool) -> String {
    let mut links = String::new();
    if searched {
        links.push_str(&format!(
            "<p class='summary'>{} results returned · {} pages indexed</p>",
            hits.len(),
            count
        ));
        if hits.is_empty() {
            links.push_str(
                "<p>No matching indexed pages. Try other words or crawl additional sites.</p>",
            );
        }
        for hit in hits {
            // The index accepts only HTTP(S) URLs. Never interpolate unescaped crawled text.
            links.push_str(&format!("<article><p class='url'>{}</p><h2><a rel='noreferrer noopener' href='{}'>{}</a></h2><p>{}</p></article>",
                escape(&hit.url),escape(&hit.url),escape(&hit.title),escape(&hit.snippet)));
        }
    } else {
        links.push_str(&format!("<p class='summary'>{count} pages indexed locally</p><p class='hint'>Search the independent Akṣaya index. Try a term or filter by <code>site:example.org</code>.</p>"));
    }
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Akṣaya Search</title><style>
:root {{color-scheme:light dark;--paper:#f7f7f3;--ink:#172420;--muted:#526660;--accent:#226d54;--border:#c8d5cb;}}
* {{box-sizing:border-box}} body {{margin:0;background:var(--paper);color:var(--ink);font:16px/1.55 system-ui,sans-serif}}
header {{padding:18px max(5vw,20px);border-bottom:1px solid var(--border);display:flex;align-items:center;justify-content:space-between}}
.brand {{color:var(--ink);font-weight:750;font-size:22px;text-decoration:none;letter-spacing:-.6px}}
header span {{color:var(--muted);font-size:13px}} main {{max-width:850px;margin:64px auto;padding:0 24px}}
h1 {{font-size:clamp(30px,5vw,49px);letter-spacing:-1.5px;margin:0 0 18px}}
form {{display:flex;gap:8px}} input {{min-width:0;flex:1;background:transparent;border:1px solid var(--border);border-radius:8px;padding:14px;color:var(--ink);font:inherit}}
button {{background:var(--accent);color:white;border:0;border-radius:8px;padding:0 20px;font:inherit;cursor:pointer}}
.summary,.hint,.url {{color:var(--muted)}} .summary {{font-size:13px;margin:20px 0 8px}}
article {{padding:18px 0;border-top:1px solid var(--border);overflow-wrap:anywhere}} article p {{margin:5px 0}} article .url {{font-size:13px}}
h2 {{font-size:20px;line-height:1.35;margin:2px 0;letter-spacing:-.3px}} h2 a {{color:var(--accent);text-decoration:none}} h2 a:hover {{text-decoration:underline}}
footer {{max-width:850px;margin:60px auto;padding:0 24px;font-size:13px;color:var(--muted)}}
@media(prefers-color-scheme:dark) {{:root {{--paper:#111915;--ink:#e1eee6;--muted:#9bad9f;--accent:#78c4a6;--border:#34463b}} button {{color:#102218}}}}
</style></head><body><header><a class="brand" href="/">Akṣaya</a><span>Independent search</span></header>
<main><h1>Find what matters.</h1><form action="/search" method="get"><input autofocus name="q" value="{}" maxlength="512" placeholder="Search the web index" aria-label="Search query" required><button>Search</button></form>{}</main>
<footer>Akṣaya Search · Open-source · No query tracking by the application</footer></body></html>"#,
        escape(query),
        links
    )
}

pub fn serve(index: Index, address: &str) -> Result<()> {
    let server = Server::http(address).map_err(|e| anyhow!("{e}"))?;
    println!("Akṣaya Search listening at http://{}", server.server_addr());
    for request in server.incoming_requests() {
        let result = handle(&index, request.url(), request.method());
        let (status, mime, body) = match result {
            Ok(r) => r,
            Err(e) => {
                eprintln!("request: {e}");
                (
                    500,
                    "text/plain; charset=utf-8",
                    "Internal search error".to_owned(),
                )
            }
        };
        let response=Response::from_string(body).with_status_code(status)
            .with_header(Header::from_bytes("Content-Type",mime).unwrap())
            .with_header(Header::from_bytes("Content-Security-Policy","default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'").unwrap())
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
    let query = url
        .query_pairs()
        .find(|(key, _)| key == "q")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    if query.chars().count() > 512 {
        return Ok((400, TEXT, "Query too long".into()));
    }
    match url.path() {
        "/health" => Ok((
            200,
            JSON,
            json!({"status":"ok","indexed_pages":index.count()?}).to_string(),
        )),
        "/" => Ok((200, HTML, render("", &[], index.count()?, false))),
        "/search" => Ok((
            200,
            HTML,
            render(&query, &index.search(&query, 20)?, index.count()?, true),
        )),
        "/api/v1/search" => {
            let limit = url
                .query_pairs()
                .find(|(k, _)| k == "limit")
                .and_then(|(_, v)| v.parse::<usize>().ok())
                .unwrap_or(20)
                .clamp(1, 50);
            Ok((200,JSON,json!({"query":query,"results":index.search(&query,limit)?,"indexed_pages":index.count()?}).to_string()))
        }
        _ => Ok((404, TEXT, "Not found".into())),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
        Ok(())
    }
}
