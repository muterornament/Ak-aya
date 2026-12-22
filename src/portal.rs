//! Read-only views over the local index; no geolocation or remote feed requests.
use crate::{index::Index, web::escape};
use anyhow::Result;
use serde_json::{json, Value};

pub(crate) fn summary(index: &Index) -> Result<Value> {
    let count = |sql: &str| index.conn.query_row(sql, [], |r| r.get::<_, i64>(0));
    let page_count = count("PRAGMA page_count")?;
    let page_size = count("PRAGMA page_size")?;
    let profile = index.memory_profile();
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "pages": index.count()?,
        "images": count("SELECT count(*) FROM media WHERE kind='image'")?,
        "videos": count("SELECT count(*) FROM media WHERE kind='video'")?,
        "articles": count("SELECT count(*) FROM page_meta WHERE article=1")?,
        "places": count("SELECT count(*) FROM listings WHERE kind='place'")?,
        "products": count("SELECT count(*) FROM listings WHERE kind='product'")?,
        "reference_entries": index.reference_count("")?,
        "route_nodes": index.route_counts()?.0,
        "route_edges": index.route_counts()?.1,
        "crawl_jobs": count("SELECT count(*) FROM crawl_jobs")?,
        "database_allocated_bytes": page_count.saturating_mul(page_size),
        "memory_profile": format!("{profile:?}").to_lowercase(),
        "sqlite_cache_target_kib": profile.cache_kib(),
        "document_limit_bytes": profile.document_bytes(),
        "frontier_limit": profile.frontier_entries()
    }))
}
fn page(title: &str, body: &str) -> String {
    format!("<!doctype html><html lang='en'><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'><title>{title} · Akṣaya</title><link rel='stylesheet' href='/style.css'></head><body><header><a class='brand' href='/'>Akṣaya</a><span>Independent search</span></header><main><nav aria-label='Search categories'><a href='/'>Web</a><a href='/places'>Places</a><a href='/shopping'>Shopping</a><a href='/index'>Index</a><a href='/services'>All services</a></nav><h1>{title}</h1>{body}</main></body></html>")
}
pub(crate) fn dashboard(index: &Index) -> Result<String> {
    let data = summary(index)?;
    let mut body =
        String::from("<p>Local index inventory and configured resource budgets.</p><dl>");
    for (key, label) in [
        ("version", "Engine version"),
        ("pages", "Web pages"),
        ("images", "Indexed images"),
        ("videos", "Indexed videos"),
        ("articles", "Articles"),
        ("places", "Imported places"),
        ("products", "Imported products"),
        ("crawl_jobs", "Scheduled crawl jobs"),
        ("reference_entries", "Reference records"),
        ("route_nodes", "Routing graph nodes"),
        ("route_edges", "Directed routing graph edges"),
        (
            "database_allocated_bytes",
            "Allocated database bytes (excludes WAL)",
        ),
        ("memory_profile", "Memory profile"),
        ("sqlite_cache_target_kib", "SQLite cache target (KiB)"),
        ("document_limit_bytes", "Document response limit (bytes)"),
        ("frontier_limit", "Crawler frontier entries"),
    ] {
        let value = data[key]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| data[key].to_string());
        body.push_str(&format!("<dt>{label}</dt><dd>{}</dd>", escape(&value)));
    }
    body.push_str("</dl><p>These are configured budgets, not measured process RAM. Listings must be imported by the operator.</p>");
    Ok(page("Index dashboard", &body))
}
pub(crate) fn listings(
    index: &Index,
    path: &str,
    q: &str,
    param: &impl Fn(&str) -> String,
) -> Result<String> {
    let places = path == "/places";
    let mut body = String::from(
        "<p>Search operator-imported listings. No live availability, maps, or price quotes.</p>",
    );
    body.push_str(&format!("<form action='{path}' method='get'><input id='query' name='q' value='{}' required maxlength='512' placeholder='Search listings' aria-label='Search listings'><button>Search</button>", escape(q)));
    let lat = param("lat");
    let lon = param("lon");
    let radius = param("radius_km");
    let radius = if radius.is_empty() { "10" } else { &radius };
    let currency = param("currency");
    let currency = if currency.is_empty() {
        "INR"
    } else {
        &currency
    };
    let by_price = param("sort") == "price";
    if places {
        body.push_str(&format!("<div class='filters'><label>Latitude <input name='lat' type='number' step='any' min='-90' max='90' required value='{}'></label><label>Longitude <input name='lon' type='number' step='any' min='-180' max='180' required value='{}'></label><label>Radius km <input name='radius_km' type='number' step='any' min='0.01' max='500' required value='{}'></label></div>",escape(&lat),escape(&lon),escape(radius)));
    } else {
        body.push_str(&format!("<div class='filters'><label>Currency <input name='currency' maxlength='3' pattern='[A-Z]{{3}}' required value='{}'></label><label>Sort <select name='sort'><option value='relevance'>Relevance</option><option value='price' {}>Lowest price</option></select></label></div>", escape(currency), if by_price {"selected"} else {""}));
    }
    body.push_str("</form>");
    if !q.is_empty() {
        let parsed = crate::query::parse(q);
        let results = if parsed.expression.is_empty() || parsed.web_only() {
            None
        } else if places {
            match (
                lat.parse::<f64>(),
                lon.parse::<f64>(),
                radius.parse::<f64>(),
            ) {
                (Ok(a), Ok(b), Ok(r))
                    if (-90.0..=90.0).contains(&a)
                        && (-180.0..=180.0).contains(&b)
                        && (0.01..=500.0).contains(&r) =>
                {
                    Some(index.local_search(q, a, b, r, 30)?)
                }
                _ => None,
            }
        } else if currency.len() == 3 && currency.bytes().all(|c| c.is_ascii_uppercase()) {
            Some(index.shopping_search(q, currency, by_price, 30)?)
        } else {
            None
        };
        match results {
            Some(hits) => {
                body.push_str(&format!("<p class='summary'>{} imported matches (up to 30)</p>",hits.len()));
                for hit in hits {
                    let l = hit.listing;
                    let metric = if let Some(km)=hit.distance_km { format!("{km:.2} km away (great-circle distance)") }
                        else { format!("{} {} minor currency units",l.price_minor.unwrap_or(0),l.currency.as_deref().unwrap_or("")) };
                    body.push_str(&format!("<article><h2><a href='{}' rel='noreferrer noopener'>{}</a></h2><p>{}</p><p>{}</p><p class='summary'>Source: {} · Observed Unix timestamp: {}</p></article>",escape(&l.source_url),escape(&l.title),escape(&l.description),escape(&metric),escape(&l.source_url),l.observed_at));
                }
            }
            None => body.push_str("<p>Enter a positive search term and valid coordinates/radius or currency. Web-only operators are not supported here.</p>")
        }
    }
    Ok(page(if places { "Places" } else { "Shopping" }, &body))
}
