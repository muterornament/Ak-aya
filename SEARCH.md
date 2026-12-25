# Akṣaya Search

**Independent, resource-conscious, open-source web search.**

This branch contains the integrated implementation of the Akṣaya search engine, part of the wider Akṣaya ecosystem. It crawls public HTML and plain text, builds its own persistent full-text index, and answers queries without a Google or other third-party search API. It is an early single-node implementation, not yet a replacement for a global search service.

## v0.12 — offline reading list

[Antarikṣa Reader](https://github.com/muterornament/Antarik-a) can save searchable plain-text snapshots to the separate personal workspace. The [reading list](docs/workspace.md#offline-reading-list) uses SQLite FTS5 with BM25 ranking, phrase and domain filters, unread and starred views, and revision checks. It adds no network endpoints or Rust dependencies.

## v0.11 — native Sheets and Slides

[Antarikṣa](https://github.com/muterornament/Antarik-a) can edit spreadsheets and slide decks using the same local Office records as the CLI. The workspace indexes source cells, titles and bullets, calculates unsaved sheets, and exports saved revisions to CSV or HTML. See [desktop commands and limits](docs/workspace.md#native-workspace).

## v0.10 — native workspace support

Antarikṣa can now search and edit local notes, tasks, plain-text Office documents and unsent mail drafts through a [bounded stdin interface](docs/workspace.md#native-workspace). Document titles and paragraphs are indexed on first use. No new HTTP routes or dependencies are required.

## v0.9 — local office and mail

The private workspace adds structured documents, bounded spreadsheet formulas, presentation decks, static HTML/CSV/text export and a local searchable plain-text mailbox with EML import/export. See [office and mailbox guide](docs/office-mail.md). Network delivery, full office file compatibility and rich document formatting remain planned.

## v0.8 — private productivity workspace

The local workspace now adds notes, tasks, calendar events, contacts and content-addressed file storage in a separate database, accessible through the local executable. See [workspace setup and limits](docs/workspace.md).

## v0.7 — unified local platform

The service directory at **/services** joins search, ten offline utilities,
dictionary, bilingual phrasebook, knowledge and scholarly references, imported
RSS/Atom news and an independent bounded Dijkstra routing engine. Data-dependent
features require licensed operator imports; no remote service or Google API is
called. These are local prototypes rather than a global production platform.

**[Platform architecture, setup, data contracts and roadmap](docs/platform.md)**

## Quick start

Install stable Rust, a C compiler and a C++14 compiler (SQLite is bundled). Run these commands from the root of the `akshaya-search` branch:

```sh
cargo build --release --locked
cargo run --release -- crawl https://www.rust-lang.org/ --max-pages 30 --delay-ms 1000
cargo run --release -- search "rust"
cargo run --release -- serve
```

Open **http://127.0.0.1:8080**. Use a site you own or have permission to crawl for testing. The crawler stays on the seed's exact origin, respects robots.txt, and follows bounded same-origin page redirects and discovers declared same-origin sitemaps. It needs network access to the chosen origin.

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
- Real-time corpus-based prefix suggestions and conservative spelling suggestions for short multiword queries.
- HTML plus text indexing and ETag/Last-Modified conditional recrawls.
- Offline calculator, unit converter, timer, stopwatch and color picker; optional browser-local history and saved pages.
- Privacy-preserving permitted indexed-text previews. This is not a comprehensive cache or archive.
- Article classification is based on HTML metadata, not verified publishers, and AI synthesis, SafeSearch, interactive maps and live data are planned; structured local/shopping indexes now accept operator-provided feeds.

**[Component branches and ownership](docs/components.md)** · **[Full feature matrix and candidate open-source integrations](docs/feature-matrix.md)**

### New API routes

```text
GET /api/v1/suggest?q=rus
GET /api/v1/search?q=rust&tab=images
GET /api/v1/search?q=rust&tab=videos
GET /api/v1/search?q=rust&tab=articles
GET /api/v1/instant?q=45%20*%2018
```

## v0.6.0 — search verticals and index visibility

- Image/video search now supports minimum dimensions and wide, square-ish, or tall aspect filtering on indexed metadata; unknown dimensions are excluded only by active dimension filters.
- Visit `/places` to search imported places using manually entered coordinates and radius; visit `/shopping` to compare explicitly imported product prices in the same currency. No automatic location access or live provider requests. Prices remain in integer minor units.
- The read-only `/index` dashboard and `/api/v1/index` show corpus counts, crawl jobs, allocated database size and configured memory budgets. These are not actual RSS measurements.
- `/api/v1/search?tab=images&q=photo&min_width=640&min_height=480&aspect=1` accepts aspect values 0 (any), 1 (wide), 2 (square-ish, within 5:6–6:5), 3 (tall).
- To try the synthetic listings locally, run `akshaya-search import-listings examples/listings.jsonl`; search cafe near 11,77 or notebook in INR. Samples are fictional.

## v0.5.0 — staged retrieval and corpus ingestion

- **Two-pass retrieval:** rank compact candidate records with weighted BM25, local PageRank, same-host near-duplicate grouping and domain diversity, then generate highlighted snippets only for the displayed results. Both passes use a single read snapshot. Explicit `nosnippet` is enforced; result cards no longer fetch preview text simply to check availability.
- **Result pages:** the web/articles UI and REST API expose page navigation, with at most 250 pre-rerank candidates per query. Each page contains 1–50 results (20 in the UI); the candidate window is fixed across pages on an unchanged index. `window_results` is not a corpus-wide match count. Ingestion can reorder rankings between requests. Image/video search remains unpaginated.
- **New query tools:** `intitle:rust`, `intitle:"memory safety"`, `inurl:guide`, `match:any`, and filter-only browsing (`site:example.org`, `filetype:txt`, `past:week`). `match:any` requires one of the unprefixed terms in addition to every `+` required term or title condition. `inurl:` is an ASCII-case-insensitive literal substring. Empty and exclusion-only searches remain empty. Title/URL filters are web/article features. Filter-only results are sorted by index recency and ranking signal, not text relevance.
- **Spelling:** bounded optimal-string-alignment (adjacent transpositions count as one edit) using stack rows, with up to two bounded vocabulary prefix ranges per word. It is a suggestion, never a silent rewrite; it is not a complete dictionary.
- **Atomic indexing:** crawler content, fingerprints, links, media and permission metadata commit together. Repeated unchanged bodies reuse stored fingerprints; normal bodies are borrowed instead of being copied. A host index supports metadata lookup. Existing v0.4.0 databases migrate additively on open.

### Import your own document corpus

```sh
cargo run --release --locked -- --memory ultra import-pages examples/documents.jsonl
cargo run --release --locked -- search "independent search"
cargo run --release --locked -- serve
```

Each UTF-8 JSONL record has an HTTP(S) source URL, title, plain text and optional links, `article`, `allow_preview` (default false), and `allow_snippet` (default true). Example URLs in the supplied sample are illustrative, not fetched webpages. Only import material you own or have permission to index. The command does not fetch URLs or bypass crawl directives. One record is committed at a time; if an invalid row fails, earlier rows remain committed. Split large feeds into batches of at most 10,000 records. Body size follows the selected memory profile; invalid/oversized records are rejected instead of truncated. Previews cannot override a false snippet permission.

```text
GET /api/v1/search?q=rust+memory&limit=20&page=2
GET /api/v1/search?q=site%3Aexample.org&limit=20&page=1
```

Pagination fields: `page`, `per_page`, `window_results`, `has_next`, and `candidate_cap_reached` (the candidate cap was reached, not proof of more accessible results).

Native release-build artifacts and the sample feed are uploaded to the [search CI workflow](https://github.com/muterornament/Ak-aya/actions/workflows/search-ci.yml) for each Windows, Linux and macOS runner; artifacts may require GitHub sign-in. The project still uses the existing SQLite schema and Rust/C/C++ toolchain, with no new external runtime or ML dependency.

## v0.4.0 — low-memory native engine

Rust remains the runtime for safe ownership, networking, indexing, query handling and storage. C performs allocation-free PageRank accumulation in fixed batches. C++ performs in-place SimHash sorting and voting. The C ABI passes borrowed, length-checked arrays; Rust owns their allocation and lifetime. SQLite is already native C. Rattle remains an optional policy/proof workstream; no Rattle compiler or proof runtime is required to search.

| Profile | SQLite main page-cache target | Page response cap | Frontier entry cap |
| --- | ---: | ---: | ---: |
| `ultra` | 512 KiB | 128 KiB | 512 |
| `low` (default) | 2 MiB | 256 KiB | 2,048 |
| `balanced` | 8 MiB | 1 MiB | 20,000 |

```sh
cargo run --release --locked -- --memory ultra serve
cargo run --release --locked -- --memory low crawl https://www.rust-lang.org/ --max-pages 30
cargo run --release --locked -- --memory balanced rebuild
cargo run --release --locked -- --memory ultra stats
```

The memory argument precedes the command; it can be combined with `--db PATH` in either order. All profiles share the same database schema, ranking math and fingerprint representation. Lower crawl budgets can skip larger pages entirely or reduce discovered URLs; use balanced for broader coverage. Robots and sitemap caps remain independent (512 KiB and 1 MiB) to avoid unsafe truncation. Cache targets are not hard process RSS limits: parser/TLS allocations, OS caches, SQLite auxiliary caches and FTS buffers still consume memory.

- Link ranking streams the existing SQLite edge table in 1,024-edge batches. No per-edge heap adjacency list is needed; at the 50,000-page prototype cap the rank arrays occupy about 1.34 MiB plus an 8 KiB batch and SQLite working memory. Repeated scans trade disk/CPU time for memory.
- SimHash uses three reusable word buffers and at most 4,094 packed shingle hashes (approximately 32 KiB), with in-place C++ sorting. Reference tests verify compatibility with v0.3.0 fingerprints.
- Fingerprint backfill loads one body at a time; local search keeps at most 100 nearest candidate IDs instead of retaining all matched descriptions; listing ingestion streams bounded JSONL lines.
- Low/ultra disable memory-mapped database I/O, use a small prepared-statement cache and allow disk-backed temporary storage. These settings are also applied in balanced.

See [memory benchmarks and tradeoffs](docs/memory.md).

## v0.3.0 — crawler, ranking and structured search engines

| Command | Operation |
|---|---|
| `schedule URL 100 1000 86400` | Store a recurring same-origin crawl job (pages, delay-ms, interval-sec) |
| `run-due 5` | Claim and process up to five eligible jobs; invoke periodically with cron or a task scheduler |
| `jobs` / `unschedule ID` | Inspect / remove an unleased crawl job |
| `backfill-fingerprints 4` | Backfill up to four batches of 128 older documents |
| `evaluate judgments.jsonl 10` | Compute nDCG@10, MRR@10 and recall@10 from human judgments |
| `import-listings feed.jsonl` | Atomically ingest a licensed, operator-supplied place or product feed |
| `local LAT LON RADIUS_KM QUERY` | Text match and great-circle distance search |
| `shopping INR QUERY` | Rank matching imported offers by price within one currency |
| `check-index` / `optimize-index` | SQLite/FTS integrity checks and FTS segment optimization |

Search controls: `expand:on` enables a small curated English synonym set; `duplicates:show` exposes near-duplicate pages; `sort:recent` orders by indexed time. Default search groups near-duplicate pages from the same host and promotes host diversity within a bounded candidate pool. Scheduled jobs persist across process restarts, honor Retry-After on HTTP 429/503 and implement bounded exponential retry. They are not a background daemon.

### Import structured feeds

Supply UTF-8 JSONL with an explicit source URL, record ID, title, description and observation time (Unix seconds). These are illustrative **test records only**, not real businesses or offers:

```json
{"kind":"place","external_id":"test-place","source_url":"https://example.org/places","title":"Fixture bookshop","description":"books","observed_at":1700000000,"latitude":11.0,"longitude":77.0}
{"kind":"product","external_id":"test-offer","source_url":"https://example.org/offers","title":"Fixture notebook","description":"laptop","observed_at":1700000000,"currency":"INR","price_minor":5000000}
```

Only import data you have rights to use. Prices are integer minor units and observations, not live quotes. Local results are limited to a 5,000-candidate lexical/latitude pool, not a global map service. No feed is bundled. API:

```text
GET /api/v1/local?q=books&lat=11&lon=77&radius_km=5
GET /api/v1/shopping?q=laptop&currency=INR&sort=price
```

Judgments are JSONL objects such as `{"query":"rust","relevant":{"https://example.org/rust":3}}` (grades 0–3).

## Rattle language integration

Akṣaya's deterministic result-window, crawl-frontier and bounded retry policies are now authored in Anthropic's Rattle language with AnTT contracts. [Original Rattle source, specs, proofs and build guide](experimental/rattle/README.md) · [Rattle workstream](https://github.com/muterornament/Ak-aya/tree/akshaya-search-rattle).

The ordinary Cargo build compiles the same Rust-compatible function bodies through a restricted source projection, keeping Windows, macOS and Linux support without needing the Rattle compiler. The portable runtime is tested; formal proof checking and native Rattle execution remain pending, and Rattle is not relied upon for production security claims.

## Technology and methods

- **Rust** core runtime; embedded SQLite FTS5 with a Unicode inverted index and weighted BM25.
- **PageRank** via iterative sparse-graph power iteration with teleportation and dangling-mass redistribution.
- **Inbound anchor text**, title weighting and a bounded relevance-first authority reranker.
- **SHA-256 exact text deduplication**, unique URL keys, fragment removal, and transactional index updates.
- **Polite breadth-first crawler:** one origin and request at a time, configurable delay and fetch budget, Google's open-source robots.txt algorithm via the Rust `robotstxt` port, noindex/nofollow handling, response-size limits and backoff on HTTP 429/503.
- **Privacy and security defaults:** local-only search server; the API cannot trigger crawls; no application query logging, remote scripts, advertising or tracking; DNS addresses are checked and pinned for a public crawl; cross-origin redirects and credentials are rejected.
- **Hardware efficiency:** SQLite page cache target of 512 KiB–8 MiB (2 MiB default), on-disk FTS index, bounded response and link extraction, configurable crawl budget, 50,000-document prototype cap, local read-only search interface.

See [architecture and references](docs/architecture.md) for tradeoffs and public research, not claims about Google's proprietary production ranking formula.

## Test and benchmark

```sh
cargo test --locked
cargo run --release --locked --example benchmark -- 1000 low
```

Tests include actual loopback HTTP crawling through robots.txt, conditional recrawls, noindex exclusion, persistent database reopening, anchor retrieval, link rank, duplicate detection, phrase and exclusion queries, indexed-date filters, media indexing, suggestions, spell correction, instant tools, and query escaping. The benchmark uses a synthetic corpus and measures indexing, signal rebuild, database bytes and query latency. GitHub Actions is configured for Windows, Linux and macOS.

## Roadmap

- Distributed frontier, cross-origin discovery with separate robots policies, and adaptive scheduling at scale.
- Compression, incremental graph processing, sharded/segmented indexes, hardware-specific profiling, measured RAM and power budgets.
- Language-aware normalization, proximity search, richer autocomplete, broader lexical resources, quality and spam controls, global near-duplicate clustering and optional semantic reranking.
- Richer image/video indexes, verified news, maps and academic indexes; webmaster tools and distributed serving.
- Expand the Rattle policy experiment to posting-list, parser, cache and queue invariants after the native proof-check workflow is validated.

## License

MIT. See [LICENSE](LICENSE). Dependencies retain their own licenses. Akṣaya is an independent project, not affiliated with Google.

## v0.6.1 — contextual query completion

- The suggestion endpoint returns complete queries for up to six plain words; the final word is completed from the indexed vocabulary and each multiword suggestion must have a matching indexed document. Single-word suggestions retain corpus frequency order. No query history is stored.
- A trailing wildcard such as `rust*`, `intitle:compil*`, or `-java*` matches a token prefix. Prefixes must contain 3–64 alphanumeric characters; at most three prefixes per query. Invalid prefix syntax returns no results.
- Date filters validate real Gregorian calendar dates (including leap years); an invalid or contradictory date range returns no results rather than silently broadening the search.
- Contextual completion examines at most 32 candidates from a bounded 512-term vocabulary range. This is lexical co-occurrence, not a language model or personalized predictions.
