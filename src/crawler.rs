use crate::{
    catalog::{Media, Metadata},
    index::{Index, Page},
    BOT, USER_AGENT,
};
use anyhow::{bail, Context, Result};
use reqwest::{
    blocking::{Client, Response},
    header::{
        CONTENT_TYPE, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, LOCATION, RETRY_AFTER,
    },
    redirect::Policy,
    StatusCode,
};
use robotstxt::DefaultMatcher;
use scraper::{ElementRef, Html, Selector};
use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    net::{IpAddr, Ipv4Addr, ToSocketAddrs},
    thread,
    time::{Duration, Instant, SystemTime},
};
use url::{Host, Url};

const MAX_RESPONSE: usize = 1024 * 1024;
const MAX_ROBOTS: usize = 512 * 1024;
const MAX_LINKS: usize = 64;
const MAX_TEXT: usize = 128_000;
const MAX_DEPTH: usize = 5;

#[derive(Debug, Clone)]
pub struct CrawlConfig {
    pub max_pages: usize,
    pub delay: Duration,
    /// Only for explicitly trusted private network or local fixture crawling.
    pub allow_private: bool,
}
impl Default for CrawlConfig {
    fn default() -> Self {
        Self {
            max_pages: 100,
            delay: Duration::from_secs(1),
            allow_private: false,
        }
    }
}
#[derive(Debug, Default, serde::Serialize)]
pub struct CrawlStats {
    pub attempted: usize,
    pub indexed: usize,
    pub duplicate: usize,
    pub not_modified: usize,
    pub blocked: usize,
    pub failed: usize,
    pub sitemap_requests: usize,
    pub redirected: usize,
    pub backoff_seconds: Option<u64>,
}

pub fn normalize(mut url: Url) -> Option<Url> {
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_fragment(None);
    if url.as_str().len() > 2048 {
        return None;
    }
    Some(url)
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || a == 0
        || a >= 240
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
        || (a == 203 && b == 0 && c == 113))
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => public_v4(v),
        IpAddr::V6(v) => {
            if let Some(mapped) = v.to_ipv4_mapped() {
                return public_v4(mapped);
            }
            let s = v.segments();
            // Conservatively accept global-unicast space only, excluding special/tunnel ranges.
            (s[0] & 0xe000) == 0x2000
                && s[0] != 0x2002
                && !(s[0] == 0x2001 && s[1] <= 0x01ff)
                && !(s[0] == 0x2001 && s[1] == 0x0db8)
        }
    }
}

fn client_for(seed: &Url, private: bool) -> Result<Client> {
    let host = seed.host().context("missing host")?;
    let port = seed.port_or_known_default().context("missing port")?;
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(5))
        .pool_max_idle_per_host(1)
        .no_proxy();
    match host {
        Host::Ipv4(ip) if !private && !public_ip(ip.into()) => bail!("non-public IP denied"),
        Host::Ipv6(ip) if !private && !public_ip(ip.into()) => bail!("non-public IP denied"),
        Host::Domain(domain) => {
            let addresses: Vec<_> = (domain, port).to_socket_addrs()?.collect();
            if addresses.is_empty() || (!private && addresses.iter().any(|a| !public_ip(a.ip()))) {
                bail!("host did not resolve exclusively to public IP addresses");
            }
            // Pin validated DNS results for this single-origin crawl.
            builder = builder.resolve_to_addrs(domain, &addresses);
        }
        _ => {}
    }
    Ok(builder.build()?)
}

fn read_bounded(response: Response, cap: usize) -> Result<String> {
    if response.content_length().is_some_and(|n| n > cap as u64) {
        bail!("response exceeds byte budget");
    }
    let mut bytes = Vec::new();
    response.take(cap as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > cap {
        bail!("response exceeds byte budget");
    }
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

fn robot_allowed(robots: &str, url: &Url) -> bool {
    DefaultMatcher::default().one_agent_allowed_by_robots(robots, BOT, url.as_str())
}

fn has_directive(text: &str, directive: &str) -> bool {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ':')
        .any(|part| part.eq_ignore_ascii_case(directive) || part.eq_ignore_ascii_case("none"))
}

fn compact_text<'a>(parts: impl Iterator<Item = &'a str>, ceiling: usize) -> String {
    let mut text = String::new();
    for part in parts {
        for word in part.split_whitespace() {
            if text.len() + word.len() + 1 > ceiling {
                return text;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(word);
        }
    }
    text
}

struct Parsed {
    page: Page,
    noindex: bool,
    metadata: Metadata,
}

fn parse_html(url: &Url, source: &str, header_robots: &str) -> Parsed {
    let doc = Html::parse_document(source);
    let selector = |s: &str| Selector::parse(s).expect("static selector");
    let title = doc
        .select(&selector("title"))
        .next()
        .map(|el| compact_text(el.text(), 512))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| url.as_str().to_owned());
    let mut noindex = has_directive(header_robots, "noindex");
    let mut nofollow = has_directive(header_robots, "nofollow");
    let mut nosnippet = has_directive(header_robots, "nosnippet");
    let mut noarchive =
        has_directive(header_robots, "noarchive") || has_directive(header_robots, "nosnippet");
    let mut noimageindex = has_directive(header_robots, "noimageindex");
    for meta in doc.select(&selector("meta[name][content]")) {
        let name = meta.value().attr("name").unwrap_or_default();
        if name.eq_ignore_ascii_case("robots") || name.eq_ignore_ascii_case(BOT) {
            let content = meta.value().attr("content").unwrap_or_default();
            noindex |= has_directive(content, "noindex");
            nofollow |= has_directive(content, "nofollow");
            nosnippet |= has_directive(content, "nosnippet");
            noarchive |= has_directive(content, "noarchive") || has_directive(content, "nosnippet");
            noimageindex |= has_directive(content, "noimageindex");
        }
    }
    let body = doc
        .select(&selector("body"))
        .next()
        .map(|element| {
            compact_text(
                element.descendants().filter_map(|node| {
                    let text = node.value().as_text()?;
                    let hidden = node.ancestors().filter_map(ElementRef::wrap).any(|parent| {
                        matches!(
                            parent.value().name(),
                            "script" | "style" | "noscript" | "template" | "svg"
                        )
                    });
                    if hidden {
                        None
                    } else {
                        Some(text.as_ref())
                    }
                }),
                MAX_TEXT,
            )
        })
        .unwrap_or_default();
    let mut links = Vec::new();
    let mut seen = HashSet::new();
    if !nofollow {
        for el in doc.select(&selector("a[href]")) {
            if el
                .value()
                .attr("rel")
                .unwrap_or_default()
                .split_whitespace()
                .any(|v| v.eq_ignore_ascii_case("nofollow"))
            {
                continue;
            }
            let Some(href) = el.value().attr("href") else {
                continue;
            };
            let Some(target) = url.join(href).ok().and_then(normalize) else {
                continue;
            };
            if target == *url || !seen.insert(target.to_string()) {
                continue;
            }
            let anchor = compact_text(el.text(), 192);
            links.push((target.to_string(), anchor));
            if links.len() >= MAX_LINKS {
                break;
            }
        }
    }
    let article = doc.select(&selector("meta[property][content]")).any(|el| {
        let property = el.value().attr("property").unwrap_or("");
        let content = el.value().attr("content").unwrap_or("");
        (property.eq_ignore_ascii_case("og:type") && content.eq_ignore_ascii_case("article"))
            || property.eq_ignore_ascii_case("article:published_time")
    });
    let mut media = Vec::new();
    let mut media_seen = HashSet::new();
    for el in doc.select(&selector("img[src],video[src],video source[src]")) {
        let kind = if el.value().name() == "img" {
            "image"
        } else {
            "video"
        };
        if kind == "image" && noimageindex {
            continue;
        }
        let Some(raw) = el.value().attr("src") else {
            continue;
        };
        let Some(target) = url.join(raw).ok().and_then(normalize) else {
            continue;
        };
        if !media_seen.insert((kind, target.to_string())) {
            continue;
        }
        let alt = el
            .value()
            .attr("alt")
            .or_else(|| el.value().attr("title"))
            .unwrap_or("");
        let label = compact_text([title.as_str(), alt].into_iter(), 512);
        media.push(Media {
            kind: kind.into(),
            url: target.to_string(),
            label,
            width: el.value().attr("width").and_then(|s| s.parse::<u32>().ok()),
            height: el
                .value()
                .attr("height")
                .and_then(|s| s.parse::<u32>().ok()),
        });
        if media.len() >= 32 {
            break;
        }
    }
    Parsed {
        metadata: Metadata {
            filetype: "html".into(),
            article,
            cache_allowed: !noarchive,
            snippet_allowed: !nosnippet,
            media,
            ..Default::default()
        },
        page: Page {
            url: url.to_string(),
            title,
            body,
            links,
        },
        noindex,
    }
}

fn enqueue_links(
    links: impl IntoIterator<Item = String>,
    origin: &url::Origin,
    depth: usize,
    cap: usize,
    queue: &mut VecDeque<(Url, usize)>,
    discovered: &mut HashSet<String>,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for target in links {
        if discovered.len() >= cap {
            break;
        }
        if let Some(u) = Url::parse(&target).ok().and_then(normalize) {
            if &u.origin() == origin && discovered.insert(u.to_string()) {
                queue.push_back((u, depth + 1));
            }
        }
    }
}

fn polite_wait(last: &mut Instant, delay: Duration) {
    let wait = delay.saturating_sub(last.elapsed());
    if !wait.is_zero() {
        thread::sleep(wait);
    }
    *last = Instant::now();
}
fn retry_after(response: &Response) -> u64 {
    response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|h| h.to_str().ok())
        .and_then(|value| {
            value.parse::<u64>().ok().or_else(|| {
                httpdate::parse_http_date(value).ok().map(|d| {
                    d.duration_since(SystemTime::now())
                        .unwrap_or_default()
                        .as_secs()
                        .saturating_add(1)
                })
            })
        })
        .unwrap_or(900)
        .max(1)
}

pub fn crawl(index: &mut Index, seed: &str, config: CrawlConfig) -> Result<CrawlStats> {
    if !(1..=10_000).contains(&config.max_pages) {
        bail!("max-pages must be 1..=10000");
    }
    if config.delay < Duration::from_millis(500) || config.delay > Duration::from_secs(60) {
        bail!("delay-ms must be 500..=60000");
    }
    let seed = normalize(Url::parse(seed)?).context("invalid HTTP(S) seed")?;
    let origin = seed.origin();
    let client = client_for(&seed, config.allow_private)?;
    let robots_url = seed.join("/robots.txt")?;
    let response = client
        .get(robots_url)
        .send()
        .context("robots.txt fetch failed; crawl stopped")?;
    if matches!(
        response.status(),
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
    ) {
        return Ok(CrawlStats {
            failed: 1,
            backoff_seconds: Some(retry_after(&response)),
            ..Default::default()
        });
    }
    let robots = match response.status() {
        StatusCode::OK => read_bounded(response, MAX_ROBOTS)?,
        StatusCode::NOT_FOUND | StatusCode::GONE => String::new(),
        status => bail!("robots.txt returned {status}; crawl stopped conservatively"),
    };
    let mut last_request = Instant::now();
    let mut queue = VecDeque::from([(seed.clone(), 0usize)]);
    let mut discovered = HashSet::from([seed.to_string()]);
    let profile = index.memory_profile();
    let frontier_cap = (crate::policy::frontier_capacity(config.max_pages as u64) as usize)
        .min(profile.frontier_entries());
    let mut stats = CrawlStats::default();
    // Respect declared, same-origin sitemaps; bound nested sitemap discovery.
    let mut maps: VecDeque<_> = crate::sitemap::declared(&robots, &seed)
        .into_iter()
        .collect();
    let mut visited_maps = HashSet::new();
    while let Some(map) = maps.pop_front() {
        if stats.sitemap_requests >= crate::sitemap::MAX_SITEMAPS {
            break;
        }
        if map.origin() != origin
            || !visited_maps.insert(map.to_string())
            || !robot_allowed(&robots, &map)
        {
            continue;
        }
        polite_wait(&mut last_request, config.delay);
        stats.sitemap_requests += 1;
        let response = match client.get(map).send() {
            Ok(r) => r,
            Err(_) => continue,
        };
        if matches!(
            response.status(),
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
        ) {
            stats.backoff_seconds = Some(retry_after(&response));
            return Ok(stats);
        }
        if !response.status().is_success() {
            continue;
        }
        let xml = match read_bounded(response, MAX_RESPONSE) {
            Ok(s) => s,
            Err(_) => continue,
        };
        match crate::sitemap::parse(&xml, &seed) {
            Ok(crate::sitemap::Sitemap::Pages(urls)) => {
                enqueue_links(urls, &origin, 0, frontier_cap, &mut queue, &mut discovered)
            }
            Ok(crate::sitemap::Sitemap::Index(urls)) => {
                for u in urls.into_iter().take(crate::sitemap::MAX_SITEMAPS) {
                    if let Ok(u) = Url::parse(&u) {
                        maps.push_back(u);
                    }
                }
            }
            Err(_) => {}
        }
    }
    while let Some((url, depth)) = queue.pop_front() {
        if stats.attempted >= config.max_pages {
            break;
        }
        if !robot_allowed(&robots, &url) {
            index.remove(url.as_str())?;
            stats.blocked += 1;
            continue;
        }
        polite_wait(&mut last_request, config.delay);
        stats.attempted += 1;
        let (etag, last_modified) = index.validators(url.as_str())?;
        let mut request = client.get(url.clone());
        if let Some(v) = etag {
            request = request.header(IF_NONE_MATCH, v);
        }
        if let Some(v) = last_modified {
            request = request.header(IF_MODIFIED_SINCE, v);
        }
        let response = match request.send() {
            Ok(r) => r,
            Err(e) => {
                eprintln!("fetch {url}: {e}");
                stats.failed += 1;
                continue;
            }
        };
        if response.status() == StatusCode::NOT_MODIFIED {
            let directives = response
                .headers()
                .get_all("x-robots-tag")
                .iter()
                .filter_map(|h| h.to_str().ok())
                .collect::<Vec<_>>()
                .join(",");
            // A new restrictive directive on a 304 conservatively invalidates the stored page.
            if [
                "noindex",
                "nofollow",
                "noarchive",
                "nosnippet",
                "noimageindex",
            ]
            .iter()
            .any(|d| has_directive(&directives, d))
            {
                index.remove(url.as_str())?;
                stats.blocked += 1;
                continue;
            }
            enqueue_links(
                index.known_links(url.as_str())?,
                &origin,
                depth,
                frontier_cap,
                &mut queue,
                &mut discovered,
            );
            stats.not_modified += 1;
            continue;
        }
        if matches!(
            response.status(),
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
        ) {
            eprintln!("origin requested backoff; stopping crawl");
            stats.backoff_seconds = Some(retry_after(&response));
            stats.failed += 1;
            break;
        }
        if matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            let target = response
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| url.join(v).ok())
                .and_then(normalize);
            if matches!(response.status().as_u16(), 301 | 308) {
                index.remove(url.as_str())?;
            }
            if let Some(target) = target.filter(|u| u.origin() == origin) {
                enqueue_links(
                    [target.to_string()],
                    &origin,
                    depth,
                    frontier_cap,
                    &mut queue,
                    &mut discovered,
                );
                stats.redirected += 1;
            } else {
                stats.failed += 1;
            }
            continue;
        }
        if matches!(response.status(), StatusCode::NOT_FOUND | StatusCode::GONE) {
            index.remove(url.as_str())?;
            stats.failed += 1;
            continue;
        }
        if !response.status().is_success() {
            stats.failed += 1;
            continue;
        }
        let mime = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let html = matches!(mime.as_str(), "text/html" | "application/xhtml+xml");
        if !html && mime != "text/plain" {
            stats.failed += 1;
            continue;
        }
        let header = response
            .headers()
            .get_all("x-robots-tag")
            .iter()
            .filter_map(|h| h.to_str().ok())
            .collect::<Vec<_>>()
            .join(",");
        let etag = response
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() <= 512)
            .map(str::to_owned);
        let last_modified = response
            .headers()
            .get(LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() <= 128)
            .map(str::to_owned);
        let source = match read_bounded(response, profile.document_bytes()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("skip {url}: {e}");
                stats.failed += 1;
                continue;
            }
        };
        let mut parsed = if html {
            parse_html(&url, &source, &header)
        } else {
            Parsed {
                page: Page {
                    url: url.to_string(),
                    title: url
                        .path()
                        .rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Text document")
                        .into(),
                    body: compact_text([source.as_str()].into_iter(), MAX_TEXT),
                    links: vec![],
                },
                noindex: has_directive(&header, "noindex"),
                metadata: Metadata {
                    filetype: "txt".into(),
                    cache_allowed: !has_directive(&header, "noarchive")
                        && !has_directive(&header, "nosnippet"),
                    snippet_allowed: !has_directive(&header, "nosnippet"),
                    ..Default::default()
                },
            }
        };
        drop(source);
        parsed.metadata.etag = etag;
        parsed.metadata.last_modified = last_modified;
        enqueue_links(
            parsed.page.links.iter().map(|(url, _)| url.clone()),
            &origin,
            depth,
            frontier_cap,
            &mut queue,
            &mut discovered,
        );
        if parsed.noindex {
            index.remove(url.as_str())?;
            stats.blocked += 1;
        } else if parsed.page.body.is_empty() {
            stats.failed += 1;
        } else if index.upsert(&parsed.page)? {
            index.update_metadata(url.as_str(), &parsed.metadata)?;
            stats.indexed += 1;
        } else {
            stats.duplicate += 1;
        }
    }
    index.rebuild_signals()?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn robots_and_html() {
        let url = Url::parse("https://example.org/").unwrap();
        let robots = "User-agent: *\nDisallow: /private\nAllow: /private/public";
        assert!(!robot_allowed(robots, &url.join("private/x").unwrap()));
        assert!(robot_allowed(robots, &url.join("private/public").unwrap()));
        let parsed = parse_html(
            &url,
            r#"<html><head><title>Rust guide</title><meta name="robots" content="noindex"></head><body>Hello<script>SECRET</script><a href="/next#fragment">Next</a><a rel="nofollow" href="/hidden">Hidden</a></body></html>"#,
            "",
        );
        assert!(parsed.noindex);
        assert!(!parsed.page.body.contains("SECRET"));
        assert_eq!(
            parsed.page.links,
            vec![("https://example.org/next".into(), "Next".into())]
        );
        assert!(
            parse_html(&url, "<body><a href='/x'>x</a></body>", "nofollow")
                .page
                .links
                .is_empty()
        );
    }
    #[test]
    fn addresses_and_urls() {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "::1",
            "::ffff:127.0.0.1",
            "100.64.0.1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()));
        }
        assert!(public_ip("1.1.1.1".parse().unwrap()));
        assert!(normalize(Url::parse("http://someone:secret@example.com").unwrap()).is_none());
        assert!(normalize(Url::parse("file:///etc/passwd").unwrap()).is_none());
    }
}
