//! Small deterministic synthetic workload; not a global web-search benchmark.
use akshaya_search::{
    index::{Index, Page},
    memory::MemoryProfile,
};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let count = std::env::args()
        .nth(1)
        .map(|s| s.parse::<usize>())
        .transpose()?
        .unwrap_or(1000)
        .clamp(1, 10_000);
    let profile: MemoryProfile = std::env::args()
        .nth(2)
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or_default();
    let path = std::env::temp_dir().join(format!(
        "akshaya-bench-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let mut index = Index::open_with_profile(&path, profile)?;
    let start = Instant::now();
    for i in 0..count {
        index.upsert(&Page {
            url: format!("https://benchmark.example/{i}"),
            title: format!("Rust systems guide {i}"),
            body: format!("Document {i} discusses memory ownership and concurrent applications."),
            links: vec![(
                format!("https://benchmark.example/{}", (i + 1) % count),
                "Rust systems".into(),
            )],
        })?;
    }
    let indexed = start.elapsed();
    let start = Instant::now();
    index.rebuild_signals()?;
    let rank = start.elapsed();
    let mut times = Vec::new();
    for _ in 0..200 {
        let start = Instant::now();
        let results = index.search("memory ownership", 20)?;
        assert!(!results.is_empty());
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    drop(index);
    let bytes = std::fs::metadata(&path)?.len();
    println!("docs={count} indexing_ms={:.1} signal_rebuild_ms={:.1} query_p50_ms={:.3} query_p95_ms={:.3} db_bytes={bytes}",indexed.as_secs_f64()*1000.,rank.as_secs_f64()*1000.,times[100],times[190]);
    let _ = std::fs::remove_file(path);
    Ok(())
}
