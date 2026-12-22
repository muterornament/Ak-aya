use akshaya_search::{
    crawler::{crawl, CrawlConfig},
    index::Index,
    memory::MemoryProfile,
    web,
};
use anyhow::{bail, Context, Result};
use std::{path::PathBuf, time::Duration};

fn usage() {
    println!("Akṣaya Search\n\nUsage:\n  akshaya-search [--db PATH] crawl URL [--max-pages N] [--delay-ms N] [--allow-private]\n  akshaya-search [--db PATH] schedule URL [PAGES] [DELAY_MS] [INTERVAL_SEC]\n  akshaya-search [--db PATH] jobs\n  akshaya-search [--db PATH] run-due [MAX_JOBS] [--allow-private]\n  akshaya-search [--db PATH] unschedule ID\n  akshaya-search [--db PATH] search QUERY\n  akshaya-search [--db PATH] serve [127.0.0.1:8080]\n  akshaya-search [--db PATH] stats\n  akshaya-search [--db PATH] evaluate JUDGMENTS.jsonl [K]\n  akshaya-search [--db PATH] backfill-fingerprints [BATCHES]\n  akshaya-search [--db PATH] import-listings FEED.jsonl\n  akshaya-search [--db PATH] import-pages DOCUMENTS.jsonl [LIMIT]\n  akshaya-search [--db PATH] local LAT LON RADIUS_KM QUERY\n  akshaya-search [--db PATH] shopping CURRENCY QUERY\n  akshaya-search services\n  akshaya-search workspace DB COMMAND (workspace --help)\n  akshaya-search tool NAME INPUT\n  akshaya-search [--db PATH] import-references FILE.jsonl [LIMIT]\n  akshaya-search [--db PATH] reference KIND QUERY\n  akshaya-search [--db PATH] remove-reference ID\n  akshaya-search [--db PATH] import-feed FILE.xml FEED_URL LANGUAGE LICENSE OBSERVED_UNIX\n  akshaya-search [--db PATH] import-routes FILE.jsonl\n  akshaya-search [--db PATH] route-nodes [QUERY]\n  akshaya-search [--db PATH] route FROM_ID TO_ID\n  akshaya-search [--db PATH] check-index\n  akshaya-search [--db PATH] optimize-index\n  akshaya-search [--db PATH] rebuild\n\nGlobal option: --memory ultra|low|balanced (default low; before command)\nDefault database: data/search.sqlite\n--allow-private is for trusted local/operator-controlled seeds only.");
}
fn run() -> Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    let mut path = PathBuf::from("data/search.sqlite");
    let mut profile = MemoryProfile::default();
    loop {
        match args.peek().map(String::as_str) {
            Some("--db") => {
                args.next();
                path = PathBuf::from(args.next().context("--db needs a path")?);
            }
            Some("--memory") => {
                args.next();
                profile = args.next().context("--memory needs a profile")?.parse()?;
            }
            _ => break,
        }
    }
    let Some(command) = args.next() else {
        usage();
        return Ok(());
    };
    if matches!(command.as_str(), "--help" | "-h" | "help") {
        usage();
        return Ok(());
    }
    // Personal data never enters the search database or search HTTP server.
    if command=="workspace" { return akshaya_search::workspace::command(args); }
    // Stateless tools and service discovery do not even open a database.
    if command=="services" {
        println!("{}",serde_json::to_string_pretty(&akshaya_search::platform::manifest())?);
        return Ok(());
    }
    if command=="tool" {
        let name=args.next().context("missing tool name")?;
        let input=args.collect::<Vec<_>>().join(" ");
        println!("{}",akshaya_search::tools::run(&name,&input)?.output);
        return Ok(());
    }
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut index = Index::open_with_profile(&path, profile)?;
    match command.as_str() {
        "crawl" => {
            let seed = args.next().context("crawl requires a seed URL")?;
            let mut config = CrawlConfig::default();
            while let Some(flag) = args.next() {
                match flag.as_str() {
                    "--max-pages" => {
                        config.max_pages = args.next().context("missing max pages")?.parse()?
                    }
                    "--delay-ms" => {
                        config.delay =
                            Duration::from_millis(args.next().context("missing delay")?.parse()?)
                    }
                    "--allow-private" => config.allow_private = true,
                    _ => bail!("unknown option {flag}"),
                }
            }
            println!("{:?}", crawl(&mut index, &seed, config)?);
        }
        "schedule" => {
            let seed = args.next().context("schedule requires a seed URL")?;
            let max_pages = args.next().map(|s| s.parse()).transpose()?.unwrap_or(100);
            let delay = args.next().map(|s| s.parse()).transpose()?.unwrap_or(1000);
            let interval = args.next().map(|s| s.parse()).transpose()?.unwrap_or(86400);
            if args.next().is_some() {
                bail!("unexpected schedule argument");
            }
            index.schedule(&seed, max_pages, delay, interval)?;
            println!("Scheduled {seed}");
        }
        "jobs" => println!("{}", serde_json::to_string_pretty(&index.jobs(1000)?)?),
        "unschedule" => {
            let id = args.next().context("missing job id")?.parse()?;
            if !index.unschedule(id)? {
                bail!("job missing or leased");
            }
        }
        "run-due" => {
            let mut limit = 5;
            let mut private = false;
            for value in args {
                if value == "--allow-private" {
                    private = true;
                } else {
                    limit = value.parse()?;
                }
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&index.run_due(limit, private)?)?
            );
        }
        "search" => {
            let query = args.collect::<Vec<_>>().join(" ");
            if query.is_empty() {
                bail!("search requires a query");
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&index.search(&query, 20)?)?
            );
        }
        "serve" => {
            let address = args.next().unwrap_or_else(|| "127.0.0.1:8080".into());
            if args.next().is_some() {
                bail!("unexpected serve option");
            }
            web::serve(index, &address)?;
        }
        "stats" => {
            println!("Indexed pages: {}", index.count()?);
            println!("Memory profile: {:?}; SQLite cache target: {} KiB; document response max: {} KiB; frontier max: {}", profile,profile.cache_kib(),profile.document_bytes()/1024,profile.frontier_entries());
        }
        "evaluate" => {
            let path = PathBuf::from(args.next().context("missing judgments file")?);
            let k = args.next().map(|s| s.parse()).transpose()?.unwrap_or(10);
            println!(
                "{}",
                serde_json::to_string_pretty(&akshaya_search::ranking::evaluate(
                    &index, &path, k
                )?)?
            );
        }
        "backfill-fingerprints" => {
            let batches: usize = args.next().map(|s| s.parse()).transpose()?.unwrap_or(4);
            if !(1..=200).contains(&batches) {
                bail!("batches must be 1..=200");
            }
            let mut total = 0;
            for _ in 0..batches {
                let n = index.backfill_fingerprints(128)?;
                total += n;
                if n < 128 {
                    break;
                }
            }
            println!("Backfilled {total} document fingerprints");
        }
        "import-pages" => {
            let path = args.next().context("missing document feed")?;
            let limit: usize = args
                .next()
                .map(|s| s.parse())
                .transpose()?
                .unwrap_or(10_000);
            if !(1..=10_000).contains(&limit) || args.next().is_some() {
                bail!("import limit must be 1..=10000");
            }
            let stats = index.import_pages(path, limit)?;
            index.rebuild_signals()?;
            println!("{}", serde_json::to_string_pretty(&stats)?);
        }
        "import-listings" => {
            let feed = args.next().context("missing feed file")?;
            println!("Processed {} listing records", index.import_listings(feed)?);
        }
        "local" => {
            let lat = args.next().context("missing latitude")?.parse()?;
            let lon = args.next().context("missing longitude")?.parse()?;
            let radius = args.next().context("missing radius (km)")?.parse()?;
            let query = args.collect::<Vec<_>>().join(" ");
            println!(
                "{}",
                serde_json::to_string_pretty(&index.local_search(&query, lat, lon, radius, 20)?)?
            );
        }
        "shopping" => {
            let currency = args.next().context("missing currency")?;
            let query = args.collect::<Vec<_>>().join(" ");
            println!(
                "{}",
                serde_json::to_string_pretty(&index.shopping_search(&query, &currency, true, 20)?)?
            );
        }
        "import-references" => {
            let path=args.next().context("missing reference file")?;
            let limit=args.next().map(|s|s.parse()).transpose()?.unwrap_or(10000);
            if args.next().is_some(){bail!("unexpected import argument");}
            println!("Imported {} reference records",index.import_references(path,limit)?);
        }
        "reference" => {
            let kind=args.next().context("missing reference kind")?;
            let query=args.collect::<Vec<_>>().join(" ");
            println!("{}",serde_json::to_string_pretty(&index.reference_search(&kind,&query,"","",20)?)?);
        }
        "remove-reference" => {
            let id=args.next().context("missing reference ID")?;
            if args.next().is_some(){bail!("unexpected argument");}
            println!("Removed: {}", index.remove_reference(&id)?);
        }
        "import-feed" => {
            let path=args.next().context("missing RSS/Atom file")?;
            let source=args.next().context("missing feed source URL")?;
            let lang=args.next().context("missing language")?;
            let license=args.next().context("missing license")?;
            let observed=args.next().context("missing observation Unix timestamp")?.parse()?;
            if args.next().is_some(){bail!("unexpected argument");}
            println!("Imported {} feed entries",index.import_feed(path,&source,&lang,&license,observed)?);
        }
        "import-routes" => {
            let path=args.next().context("missing graph file")?;
            if args.next().is_some(){bail!("unexpected argument");}
            let (nodes,edges)=index.import_routes(path)?;
            println!("Imported {nodes} nodes and {edges} directed edges");
        }
        "route-nodes" => {
            let query=args.collect::<Vec<_>>().join(" ");
            println!("{}",serde_json::to_string_pretty(&index.route_nodes(&query)?)?);
        }
        "route" => {
            let from=args.next().context("missing from ID")?.parse()?;
            let to=args.next().context("missing to ID")?.parse()?;
            if args.next().is_some(){bail!("unexpected route argument");}
            println!("{}",serde_json::to_string_pretty(&index.route(from,to)?)?);
        }
        "check-index" => {
            index.check_index()?;
            println!("Index integrity checks passed.");
        }
        "optimize-index" => {
            index.optimize_index()?;
            println!("FTS indexes optimized.");
        }
        "rebuild" => {
            index.rebuild_signals()?;
            println!("Link and anchor signals rebuilt.");
        }
        _ => {
            usage();
            bail!("unknown command: {command}");
        }
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("Akṣaya: {error:#}");
        std::process::exit(1)
    }
}
