use crate::{
    index::{Index, Page},
    BOT, USER_AGENT,
};
use anyhow::{bail, Context, Result};
use reqwest::{
    blocking::{Client, Response},
    header::CONTENT_TYPE,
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
    time::{Duration, Instant},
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
#[derive(Debug, Default)]
pub struct CrawlStats {
    pub attempted: usize,
    pub indexed: usize,
    pub duplicate: usize,
    pub blocked: usize,
    pub failed: usize,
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
    Ok(String::from_utf8_lossy(&bytes).into_owned())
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
    for meta in doc.select(&selector("meta[name][content]")) {
        let name = meta.value().attr("name").unwrap_or_default();
        if name.eq_ignore_ascii_case("robots") || name.eq_ignore_ascii_case(BOT) {
            let content = meta.value().attr("content").unwrap_or_default();
            noindex |= has_directive(content, "noindex");
            nofollow |= has_directive(content, "nofollow");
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
    Parsed {
        page: Page {
            url: url.to_string(),
            title,
            body,
            links,
        },
        noindex,
    }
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
    let robots = match response.status() {
        StatusCode::OK => read_bounded(response, MAX_ROBOTS)?,
        StatusCode::NOT_FOUND | StatusCode::GONE => String::new(),
        status => bail!("robots.txt returned {status}; crawl stopped conservatively"),
    };
    let mut last_request = Instant::now();
    let mut queue = VecDeque::from([(seed.clone(), 0usize)]);
    let mut discovered = HashSet::from([seed.to_string()]);
    let frontier_cap = config.max_pages.saturating_mul(4).min(20_000);
    let mut stats = CrawlStats::default();
    while let Some((url, depth)) = queue.pop_front() {
        if stats.attempted >= config.max_pages {
            break;
        }
        if !robot_allowed(&robots, &url) {
            stats.blocked += 1;
            continue;
        }
        let wait = config.delay.saturating_sub(last_request.elapsed());
        if !wait.is_zero() {
            thread::sleep(wait);
        }
        last_request = Instant::now();
        stats.attempted += 1;
        let response = match client.get(url.clone()).send() {
            Ok(r) => r,
            Err(e) => {
                eprintln!("fetch {url}: {e}");
                stats.failed += 1;
                continue;
            }
        };
        if matches!(
            response.status(),
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
        ) {
            eprintln!("origin requested backoff; stopping crawl");
            stats.failed += 1;
            break;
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
            .unwrap_or("");
        if !(mime.starts_with("text/html") || mime.starts_with("application/xhtml+xml")) {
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
        let source = match read_bounded(response, MAX_RESPONSE) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("skip {url}: {e}");
                stats.failed += 1;
                continue;
            }
        };
        let parsed = parse_html(&url, &source, &header);
        if depth < MAX_DEPTH {
            for (target, _) in &parsed.page.links {
                if discovered.len() >= frontier_cap {
                    break;
                }
                if let Ok(target_url) = Url::parse(target) {
                    if target_url.origin() == origin && discovered.insert(target.clone()) {
                        queue.push_back((target_url, depth + 1));
                    }
                }
            }
        }
        if parsed.noindex {
            index.remove(url.as_str())?;
            stats.blocked += 1;
        } else if parsed.page.body.is_empty() {
            stats.failed += 1;
        } else if index.upsert(&parsed.page)? {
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
