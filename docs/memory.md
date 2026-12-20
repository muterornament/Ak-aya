# Memory-first execution

Akṣaya is primarily Rust with SQLite (C) and two native C/C++ kernels. It does not run a JVM, Python interpreter, JavaScript server runtime, browser engine or AI model for ordinary queries. Rattle source policies continue to be projected into portable Rust during the build; native proof verification is experimental.

## Reproduce a memory benchmark on Linux

The workload indexes 10,000 deterministic synthetic pages, computes link signals and repeats 200 queries. The utility calls Linux wait4 and reports process peak resident set size (KiB); it includes application and native memory but not the separate benchmark launcher, shared OS filesystem cache or unrelated processes.

```sh
cargo build --locked --release --example benchmark
cc -O2 scripts/measure-rss.c -o /tmp/akshaya-measure-rss
for profile in ultra low balanced; do
  /tmp/akshaya-measure-rss target/release/examples/benchmark 10000 "$profile"
done
```

Use the same machine, toolchain, build mode and inputs when comparing revisions. For a before/after test, build v0.3.0 (commit `3f363313029c5c684c5eda6e54a44eccfb390f2c`) in a separate checkout and run its benchmark without a profile argument. Measure real crawl, query concurrency and indexing workloads separately. The synthetic benchmark is not a hard memory limit or a production-scale throughput claim.

## Tradeoffs

Disk-streamed PageRank repeatedly scans/joins edges, trading CPU and I/O for a heap working set proportional to the document count instead of edge count. SQLite and the OS have memory beyond the page-cache target. Ultra and low profiles deliberately reject over-budget pages rather than indexing truncated HTML; that reduces crawl completeness. The robots/sitemap limits remain independent. A site can still exercise worst-case DOM/parser allocations within the response cap. The HTTP server and TLS stack also allocate memory; these are not eliminated by the native kernels.

No global allocator replacement, unsafe hand-written HTML parser, or forced system-memory limit is used. Rust maintains buffer lifetimes and validates native calls. Future work: a standards-compliant streaming HTML extractor; compressed posting lists; representative dense-graph, live crawling and concurrent-serving memory benchmarks; OS-level container/cgroup budgets for hard operational limits.

## Initial measured result

On one Linux x86-64 environment using Rust 1.100.1 debug builds and the native wait4 launcher, the same 10,000 synthetic documents produced the following single-run measurements:

| Revision/profile | Peak RSS (KiB) | Peak RSS (MiB) | Reduction from v0.3.0 | Database bytes |
| --- | ---: | ---: | ---: | ---: |
| v0.3.0 | 15,468 | 15.11 | — | 7,757,824 |
| v0.4.0 low | 8,392 | 8.20 | 45.7% | 7,757,824 |
| v0.4.0 ultra | 6,792 | 6.63 | 56.1% | 7,757,824 |

These are observed peak RSS values, not fixed guarantees. The benchmark does not include live HTTP crawling, TLS or concurrent serving. Run multiple repetitions on target hardware for a stable comparison.


## v0.5.0 retrieval changes

Ranking materializes compact candidate metadata rather than dozens or hundreds of full snippets, then reads only the displayed snippet rows inside a read snapshot. The paginated web API always considers a fixed 250-candidate window to keep page ordering stable on an unchanged index; the CLI/library top-k path retains its smaller limit-dependent window. This is a bounded design, not a guarantee of lower process RSS. Indexing also borrows unmodified text and skips recomputing stored fingerprints when body hashes are unchanged. The host index adds some disk overhead. Repeated representative benchmark runs are necessary to quantify peak memory and latency.
