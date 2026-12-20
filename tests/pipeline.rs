use akshaya_search::{
    crawler::{crawl, CrawlConfig},
    index::Index,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use tiny_http::{Header, Response, Server};

#[test]
fn live_http_crawl_persist_and_retrieve() -> anyhow::Result<()> {
    // A real HTTP fixture: no mock crawler or fake search responses.
    let server = Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let base = format!("http://{}", server.server_addr());
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let stopped = Arc::new(AtomicBool::new(false));
    let (thread_seen, thread_stop) = (seen.clone(), stopped.clone());
    let worker = thread::spawn(move || {
        while !thread_stop.load(Ordering::Relaxed) {
            let Some(req) = server.recv_timeout(Duration::from_millis(100)).unwrap() else {
                continue;
            };
            let path = req.url().to_owned();
            thread_seen.lock().unwrap().push(path.clone());
            let (body,mime,status)=match path.as_str() {
                "/robots.txt"=>("User-agent: *\nDisallow: /blocked","text/plain",200),
                "/"=>("<html><title>Systems engineering</title><body>Rust memory safety <a href='/guide'>ownership handbook</a> <a href='/blocked'>blocked</a> <a href='/hidden'>hidden</a></body></html>","text/html",200),
                "/guide"=>("<html><title>Programming guide</title><body>Borrowing and lifetimes.</body></html>","text/html",200),
                "/hidden"=>("<html><meta name='robots' content='noindex'><body>Invisible confidential fixture</body></html>","text/html",200),
                _=>("unexpected","text/plain",404)
            };
            let _ = req.respond(
                Response::from_string(body)
                    .with_status_code(status)
                    .with_header(Header::from_bytes("Content-Type", mime).unwrap()),
            );
        }
    });
    let path = std::env::temp_dir().join(format!(
        "akshaya-test-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let result = (|| -> anyhow::Result<()> {
        let mut index = Index::open(&path)?;
        assert!(
            crawl(&mut index, &base, CrawlConfig::default()).is_err(),
            "private seed should be denied by default"
        );
        let stats = crawl(
            &mut index,
            &base,
            CrawlConfig {
                max_pages: 8,
                delay: Duration::from_millis(500),
                allow_private: true,
            },
        )?;
        assert_eq!(stats.indexed, 2);
        assert_eq!(stats.blocked, 2);
        assert_eq!(index.count()?, 2);
        drop(index);
        let reopened = Index::open(&path)?;
        assert_eq!(reopened.search("rust", 10)?[0].title, "Systems engineering");
        assert_eq!(
            reopened.search("handbook", 10)?[0].url,
            format!("{base}/guide")
        );
        assert!(reopened.search("confidential", 10)?.is_empty());
        assert!(reopened.search("borrowing", 10)?[0].authority > 0.0);
        assert!(!seen.lock().unwrap().iter().any(|p| p == "/blocked"));
        Ok(())
    })();
    stopped.store(true, Ordering::Relaxed);
    worker.join().unwrap();
    let _ = std::fs::remove_file(path);
    result
}
