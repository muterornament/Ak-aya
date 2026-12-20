use akshaya_search::{
    crawler::{crawl, CrawlConfig},
    index::Index,
};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};
use tiny_http::{Header, Response, Server};
#[test]
fn conditional_crawl_discovers_media_and_text() -> anyhow::Result<()> {
    let server = Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let base = format!("http://{}", server.server_addr());
    let stop = Arc::new(AtomicBool::new(false));
    let conditional = Arc::new(AtomicUsize::new(0));
    let (s, c) = (stop.clone(), conditional.clone());
    let worker = thread::spawn(move || {
        while !s.load(Ordering::Relaxed) {
            let Some(req) = server.recv_timeout(Duration::from_millis(100)).unwrap() else {
                continue;
            };
            let path = req.url().to_string();
            let unchanged = req
                .headers()
                .iter()
                .any(|h| h.field.equiv("If-None-Match") && h.value.as_str() == "\"v1\"");
            let (body,mime,code)=match path.as_str(){
            "/robots.txt"=>("User-agent: *\nDisallow: /blocked","text/plain",200),
            "/" if unchanged=>{c.fetch_add(1,Ordering::Relaxed);("","text/html",304)},
            "/"=>("<html><head><title>Rust reference</title><meta property='og:type' content='article'></head><body>Rust ownership <img src='/diagram.png' alt='memory diagram' width='640' height='480'><video src='/lesson.mp4'></video><a href='/manual.txt'>manual</a></body></html>","text/html",200),
            "/manual.txt"=>("This is a plain text handbook for Rust.","text/plain",200),
            _=>("unexpected","text/plain",404)
        };
            let _ = req.respond(
                Response::from_string(body)
                    .with_status_code(code)
                    .with_header(Header::from_bytes("Content-Type", mime).unwrap())
                    .with_header(Header::from_bytes("ETag", "\"v1\"").unwrap()),
            );
        }
    });
    let result = (|| -> anyhow::Result<()> {
        let mut index = Index::open(":memory:")?;
        let config = CrawlConfig {
            max_pages: 3,
            delay: Duration::from_millis(500),
            allow_private: true,
        };
        let first = crawl(&mut index, &base, config.clone())?;
        assert_eq!(first.indexed, 2);
        assert_eq!(index.media_search("diagram", "image", 5)?.len(), 1);
        assert_eq!(index.search("handbook filetype:txt", 10)?.len(), 1);
        assert_eq!(index.search_tab("ownership", 10, true)?.len(), 1);
        let second = crawl(&mut index, &base, config)?;
        assert_eq!(second.not_modified, 1);
        assert_eq!(second.indexed, 1); // cached outgoing links still traverse.
        assert_eq!(conditional.load(Ordering::Relaxed), 1);
        Ok(())
    })();
    stop.store(true, Ordering::Relaxed);
    worker.join().unwrap();
    result
}
