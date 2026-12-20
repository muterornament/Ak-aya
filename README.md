# Akṣaya Search

**Independent, resource-conscious, open-source web search.**

This branch contains the integrated implementation of the Akṣaya search engine, part of the wider Akṣaya ecosystem. It crawls public HTML and plain text, builds its own persistent full-text index, and answers queries without a Google or other third-party search API. It is an early single-node implementation, not yet a replacement for a global search service.

## Quick start

Install stable Rust and a C compiler (SQLite is bundled). Run these commands from the root of the `akshaya-search` branch:

```sh
cargo build --release --locked
cargo run --release -- crawl https://www.rust-lang.org/ --max-pages 30 --delay-ms 1000
cargo run --release -- search "rust"
cargo run --release -- serve
```

Open **http://127.0.0.1:8080**. Use a site you own or have permission to crawl for testing. The crawler stays on the seed's exact origin, respects robots.txt, and does not follow redirects (provide a canonical seed URL). It needs network access to the chosen origin.

The default database is `data/search.sqlite`. To choose another database, put `--db PATH` before the command. To crawl another origin, run the crawl command again using the same database. A local/private fixture requires explicitly passing `--allow-private` (never use this flag with untrusted seeds).

| Command | Purpose |
|---|---|
| `crawl URL --max-pages 100 --delay-ms 1000` | Discover and index HTML and plain-text pages |
| `search QUERY` | Print ranked results as JSON |
| `serve 127.0.0.1:8080` | Local browser UI and read-only REST API |
| `stats` | Count indexed pages |
| `rebuild` | Refresh PageRank and inbound anchor text signals |

### Search API

```
GET /api/v1/search?q=rust+memory&limit=20
GET /health
```

Search supports Unicode word tokens, conjunctive matching, and the host/subdomain filter `site:example.org`. The API returns title, URL, text snippet, score and local authority. The user interface is plain server-rendered HTML and small first-party JavaScript, with no frontend framework or external assets.

## Modern search features

Akṣaya now has a unified results page with **Web, Images, Videos and Articles** tabs, indexed-media metadata, query highlighting, source excerpts, sitelinks and related indexed terms. Its results come from its own index; image/video previews are intentionally not loaded from external sites.

- Query operators: `"exact phrase"`, `+required`, `-excluded`, `site:example.org`, `filetype:html`, `filetype:txt`, `after:2025-01-01`, `before:2026-01-01`, and `past:week`. Date filters use index timestamps.
- Real-time corpus-based prefix suggestions and conservative single-word spelling suggestions.
- HTML plus text indexing and ETag/Last-Modified conditional recrawls.
- Offline calculator, unit converter, timer, stopwatch and color picker; optional browser-local history and saved pages.
- Privacy-preserving permitted indexed-text previews. This is not a comprehensive cache or archive.
- Article classification is based on HTML metadata, not verified publishers, and AI synthesis, SafeSearch, maps, shopping and live data are planned.

**[Component branches and ownership](docs/components.md)** · **[Full feature matrix and candidate open-source integrations](docs/feature-matrix.md)**

### New API routes

```text
GET /api/v1/suggest?q=rus
GET /api/v1/search?q=rust&tab=images
GET /api/v1/search?q=rust&tab=videos
GET /api/v1/search?q=rust&tab=articles
GET /api/v1/instant?q=45%20*%2018
```

## Rattle language integration

Akṣaya's deterministic result-window and crawl-frontier policies are now authored in Anthropic's Rattle language with AnTT contracts. [Original Rattle source, specs, proofs and build guide](experimental/rattle/README.md) · [Rattle workstream](https://github.com/muterornament/Ak-aya/tree/akshaya-search-rattle).

The ordinary Cargo build compiles the same Rust-compatible function bodies through a restricted source projection, keeping Windows, macOS and Linux support without needing the Rattle compiler. The portable runtime is tested; formal proof checking and native Rattle execution remain pending, and Rattle is not relied upon for production security claims.

## Technology and methods

- **Rust** core runtime; embedded SQLite FTS5 with a Unicode inverted index and weighted BM25.
- **PageRank** via iterative sparse-graph power iteration with teleportation and dangling-mass redistribution.
- **Inbound anchor text**, title weighting and a bounded relevance-first authority reranker.
- **SHA-256 exact text deduplication**, unique URL keys, fragment removal, and transactional index updates.
- **Polite breadth-first crawler:** one origin and request at a time, configurable delay and fetch budget, Google's open-source robots.txt algorithm via the Rust `robotstxt` port, noindex/nofollow handling, response-size limits and backoff on HTTP 429/503.
- **Privacy and security defaults:** local-only search server; the API cannot trigger crawls; no application query logging, remote scripts, advertising or tracking; DNS addresses are checked and pinned for a public crawl; redirects and credentials are rejected.
- **Hardware efficiency:** SQLite page cache target of 8 MiB, on-disk FTS index, bounded response and link extraction, configurable crawl budget, 50,000-document prototype cap, local read-only search interface.

See [architecture and references](docs/architecture.md) for tradeoffs and public research, not claims about Google's proprietary production ranking formula.

## Test and benchmark

```sh
cargo test --locked
cargo run --release --locked --example benchmark -- 1000
```

Tests include actual loopback HTTP crawling through robots.txt, conditional recrawls, noindex exclusion, persistent database reopening, anchor retrieval, link rank, duplicate detection, phrase and exclusion queries, indexed-date filters, media indexing, suggestions, spell correction, instant tools, and query escaping. The benchmark uses a synthetic corpus and measures indexing, signal rebuild, database bytes and query latency. GitHub Actions is configured for Windows, Linux and macOS.

## Roadmap

- Incremental recrawl scheduling, sitemap ingestion, redirect handling and broader multi-origin crawl scheduling.
- Compression, incremental graph processing, sharded/segmented indexes, hardware-specific profiling, measured RAM and power budgets.
- Language-aware normalization, proximity search, multiword spelling correction, richer autocomplete, quality and spam controls, near-duplicate clustering and optional semantic reranking.
- Richer image/video indexes, verified news, maps and academic indexes; webmaster tools and distributed serving.
- Expand the Rattle policy experiment to posting-list, parser, cache and queue invariants after the native proof-check workflow is validated.

## License

MIT. See [LICENSE](LICENSE). Dependencies retain their own licenses. Akṣaya is an independent project, not affiliated with Google.
