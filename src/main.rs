use akshaya_search::{
    crawler::{crawl, CrawlConfig},
    index::Index,
    web,
};
use anyhow::{bail, Context, Result};
use std::{path::PathBuf, time::Duration};

fn usage() {
    println!("Akṣaya Search\n\nUsage:\n  akshaya-search [--db PATH] crawl URL [--max-pages N] [--delay-ms N] [--allow-private]\n  akshaya-search [--db PATH] search QUERY\n  akshaya-search [--db PATH] serve [127.0.0.1:8080]\n  akshaya-search [--db PATH] stats\n  akshaya-search [--db PATH] rebuild\n\nDefault database: data/search.sqlite\n--allow-private is for trusted local/operator-controlled seeds only.");
}
fn run() -> Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    let mut path = PathBuf::from("data/search.sqlite");
    if args.peek().is_some_and(|s| s == "--db") {
        args.next();
        path = PathBuf::from(args.next().context("--db needs a path")?);
    }
    let Some(command) = args.next() else {
        usage();
        return Ok(());
    };
    if matches!(command.as_str(), "--help" | "-h" | "help") {
        usage();
        return Ok(());
    }
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut index = Index::open(&path)?;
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
