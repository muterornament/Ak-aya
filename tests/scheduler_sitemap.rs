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
fn persistent_scheduler_crawls_sitemap_and_same_origin_redirect() -> anyhow::Result<()> {
    let server = Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let base = format!("http://{}", server.server_addr());
    let mirror = base.clone();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let (requests, finished) = (seen.clone(), stop.clone());
    let worker = thread::spawn(move || {
        while !finished.load(Ordering::Relaxed) {
            let Some(req) = server.recv_timeout(Duration::from_millis(100)).unwrap() else {
                continue;
            };
            let path = req.url().to_owned();
            requests.lock().unwrap().push(path.clone());
            let (body,mime,status,location)=match path.as_str(){
            "/robots.txt"=>(format!("User-agent: *\nDisallow: /blocked\nSitemap: {mirror}/sitemap.xml"),"text/plain",200,None),
            "/sitemap.xml"=>(format!("<sitemapindex><sitemap><loc>{mirror}/pages.xml</loc></sitemap></sitemapindex>"),"application/xml",200,None),
            "/pages.xml"=>(format!("<urlset><url><loc>{mirror}/old</loc></url><url><loc>{mirror}/blocked</loc></url><url><loc>{mirror}/outside</loc></url></urlset>"),"application/xml",200,None),
            "/" => ("<title>Front page</title><body>Search homepage.</body>".into(),"text/html",200,None),
            "/old"=>("".into(),"text/html",301,Some("/new")),
            "/new"=>("<title>New canonical</title><body>Persistent sitemap discovery.</body>".into(),"text/html",200,None),
            "/outside"=>("".into(),"text/html",302,Some("http://169.254.169.254/latest/meta-data/")),
            "/busy"=>("later".into(),"text/plain",429,None),
            _=>("unexpected".into(),"text/plain",404,None)
        };
            let mut response = Response::from_string(body)
                .with_status_code(status)
                .with_header(Header::from_bytes("Content-Type", mime).unwrap());
            if let Some(dest) = location {
                response = response.with_header(Header::from_bytes("Location", dest).unwrap());
            }
            if status == 429 {
                response = response.with_header(Header::from_bytes("Retry-After", "1800").unwrap());
            }
            let _ = req.respond(response);
        }
    });
    let path = std::env::temp_dir().join(format!(
        "akshaya-schedule-test-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let result = (|| -> anyhow::Result<()> {
        let mut idx = Index::open(&path)?;
        idx.schedule(&base, 6, 500, 3600)?;
        drop(idx);
        let mut idx = Index::open(&path)?;
        let results = idx.run_due(1, true)?;
        assert_eq!(results.len(), 1);
        let stats = results[0].stats.as_ref().unwrap();
        assert_eq!(stats.sitemap_requests, 2);
        assert_eq!(stats.redirected, 1);
        assert_eq!(stats.indexed, 2);
        assert_eq!(stats.blocked, 1);
        assert_eq!(
            idx.search("persistent discovery", 10)?[0].url,
            format!("{base}/new")
        );
        assert!(idx.run_due(1, true)?.is_empty());
        assert!(!seen.lock().unwrap().iter().any(|p| p == "/blocked"));
        let stats = crawl(
            &mut idx,
            &format!("{base}/busy"),
            CrawlConfig {
                max_pages: 1,
                delay: Duration::from_millis(500),
                allow_private: true,
            },
        )?;
        assert_eq!(stats.backoff_seconds, Some(1800));
        Ok(())
    })();
    stop.store(true, Ordering::Relaxed);
    worker.join().unwrap();
    let _ = std::fs::remove_file(path);
    result
}
