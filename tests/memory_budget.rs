use akshaya_search::{
    crawler::{crawl, CrawlConfig},
    index::Index,
    memory::MemoryProfile,
};
use std::{thread, time::Duration};
use tiny_http::{Header, Response, Server};

#[test]
fn oversized_page_is_skipped_not_truncated() -> anyhow::Result<()> {
    let server = Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let url = format!("http://{}", server.server_addr());
    let worker = thread::spawn(move || {
        for _ in 0..4 {
            let Some(req) = server.recv_timeout(Duration::from_secs(10)).unwrap() else {
                return;
            };
            let body = if req.url() == "/robots.txt" {
                "User-agent: *\nAllow: /".to_owned()
            } else {
                "oversized content ".repeat(9000)
            };
            let _ = req.respond(
                Response::from_string(body)
                    .with_header(Header::from_bytes("Content-Type", "text/plain").unwrap()),
            );
        }
    });
    let config = CrawlConfig {
        max_pages: 1,
        delay: Duration::from_millis(500),
        allow_private: true,
    };
    let mut ultra = Index::open_with_profile(":memory:", MemoryProfile::Ultra)?;
    let stats = crawl(&mut ultra, &url, config.clone())?;
    assert_eq!(stats.failed, 1);
    assert_eq!(ultra.count()?, 0);
    let mut low = Index::open_with_profile(":memory:", MemoryProfile::Low)?;
    let stats = crawl(&mut low, &url, config)?;
    assert_eq!(stats.indexed, 1);
    assert_eq!(low.count()?, 1);
    worker.join().unwrap();
    Ok(())
}
