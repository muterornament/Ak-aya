# Architecture and public research

## Pipeline

```text
Trusted operator seed -> origin-scoped frontier -> robots policy -> bounded HTTP fetch
  -> HTML/text, metadata and link extraction -> transaction -> SQLite pages + FTS5 + link graph
  -> PageRank + inbound anchor aggregation -> relevance-first candidate rerank
  -> JSON API / accessible HTML search
```

## Ranking model

FTS5 BM25 searches title (weight 5), body (1) and inbound anchors (1.5). For each query, the strongest lexical candidates are selected (at most 250), then reordered by:

```text
score = lexical_score * (1 + 0.15 * ln(1 + local_pagerank * indexed_pages))
```

The PageRank graph includes observed links between indexed pages only. Self-links are ignored and dangling mass is redistributed uniformly; damping is 0.85, with at most 30 iterations. Anchor text uses at most 32 distinct inbound strings, each capped at extraction. These are practical prototype choices, not Google's ranking weights. They are subject to evaluation and future calibration. BM25 is a standard information-retrieval method, not a claim about Google's current lexical scorer.

## Public references

- Sergey Brin and Lawrence Page (1998), [The Anatomy of a Large-Scale Hypertextual Web Search Engine](https://research.google/pubs/the-anatomy-of-a-large-scale-hypertextual-web-search-engine/): historical search architecture, link-based ranking and anchor text.
- Google Search Central, [Guide to Google Search ranking systems](https://developers.google.com/search/docs/ranking/ranking-systems-guide): public descriptions of link analysis, deduplication, freshness and multiple ranking systems.
- Google, [How Search organizes information](https://www.google.com/search/howsearchworks/how-search-works/organizing-information/): crawling, indexing and updates.
- Stanford CS276, [Information Retrieval: Probabilistic Retrieval and BM25](https://web.stanford.edu/class/cs276/19handouts/lecture7-probir-6per.pdf): standard lexical scoring.
- [RFC 9309](https://www.rfc-editor.org/rfc/rfc9309.html): robots exclusion protocol. The engine uses [robotstxt](https://docs.rs/robotstxt/0.3.0/robotstxt/), a Rust port of [Google's open-source matcher](https://github.com/google/robotstxt). Network handling is intentionally conservative, not a complete RFC 9309 conformance claim.
- [SQLite FTS5](https://sqlite.org/fts5.html): disk-backed inverted index, ranking and snippets.

## Resource budgets and boundaries

The single-worker crawler has selectable response caps of 128 KiB, 256 KiB (default) or 1 MiB; robots retain a separate 512 KiB cap. It extracts up to 128 KB text and 64 links per page, five discovery hops, and up to 512, 2,048 or 20,000 frontier entries, with a configurable delay of 0.5–60 seconds. SQLite cache targets are 512 KiB, 2 MiB or 8 MiB, and maximum page count is 262,144 (about 1 GiB at 4 KiB per page). These are not hard process-memory or disk quotas. Link graph rank uses disk-streamed edge batches with O(V) Rust arrays, at the cost of repeated joins and scans. See [memory budgets and benchmark](memory.md).

## Unified query, catalog and UI

The query parser builds escaped FTS phrases and AND/NOT expressions, applies bound domain, filetype and indexing-time filters, and exposes snippets as plain text plus highlight spans. The FTS5 vocabulary provides bounded prefix suggestions and Levenshtein typo candidates without storing queries. The page metadata table stores crawl validators, index time, content type, article markers and preview/snippet permissions. A separate embedded FTS5 media index contains bounded image and video URL/label metadata joined to their source pages. This is not a full media or news crawler.

The server delivers same-origin HTML, stylesheet and JavaScript, with a restrictive content security policy. Media results link to media and source pages without loading remote assets. The frontend's saved pages/history are opt-in localStorage. The instant parser uses a bounded arithmetic grammar rather than evaluating arbitrary code. See the [feature matrix](feature-matrix.md) for the exact boundaries.

## Rattle policy workstream

Four resource policies are authored in `experimental/rattle/policy/src/lib.rt`: result limits, candidate-window size, frontier capacity and retry delay. Cargo generates the ordinary Rust-compatible bodies without proof clauses and compiles them with rustc; the optional proof checker is a separate experiment using a pinned upstream Rattle toolchain. See [Rattle integration and trust boundaries](../experimental/rattle/README.md). The portable runtime is tested, not formally verified.

## Current limitations

- Sequential and single-origin per crawl; bounded same-origin page redirects and sitemap discovery; no JavaScript rendering or authentication. Persistent scheduled jobs require a periodic operator invocation..
- HTML and plain text only; UTF-8 lossy decoding, no charset detection. Canonical tags and PDF/office extraction remain unimplemented. Conditional requests use ETag and Last-Modified when provided.
- Robots rules are fetched for each crawl and stop on unexpected status or redirects. Discovered URLs blocked by robots are removed from this local index; undiscovered stale entries may remain until a later crawl or maintenance. Site owners should be given a deletion workflow before public service deployment.
- Exact extracted-text hashing, not near-duplicate clustering. Incoming links to deduplicated pages are not remapped.
- Link analysis is vulnerable to link spam without quality controls. Crawl breadth and tokenization can bias relevance. No server/user profiling, generated AI summaries, paid results or proprietary models. Local browser history/saving is opt-in.
- The API is intended for local development, not hostile public deployment. Add TLS, authentication if appropriate, rate limiting, connection limits, resource isolation, moderation and data governance before deploying publicly.
- The engine is not yet globally distributed and does not promise Google-equivalent ranking, scale, quality or hardware savings. Benchmark real corpora before claiming performance.

## v0.3.0 extensions

- Durable SQLite crawl jobs with per-origin scheduling, leases, bounded retry delays and HTTP Retry-After handling. XML parsing is restricted to 1 MiB, no DTD, at most 25,000 nodes, 5,000 locations and four same-origin sitemap requests per crawl.
- Conservative near-duplicate suppression uses 64-bit SimHash on up to 4,096 words, distinct three-word shingles, a Hamming threshold of four and length similarity of at least 85%. The fingerprint is persisted, and grouping is bounded to reranking candidates from the same host. See [Manku et al., Detecting Near-Duplicates for Web Crawling (2007)](https://research.google/pubs/detecting-near-duplicates-for-web-crawling/). This is an independent implementation, not Google's production code or weights.
- Bounded host diversification, explicit indexed-time sort, opt-in small English synonym dictionary, and multiword spelling suggestions. Offline relevance evaluation reports nDCG, reciprocal-rank and recall over graded judgments.
- Separate structured FTS5 listing index for operator-supplied places/products; transactional bounded ingestion (4 MiB, 10,000 rows per feed, 50,000 total records). Local search uses great-circle distance on a capped lexical/latitude candidate pool; shopping compares integer prices only within one currency. Both return source and observation time.
- Index maintenance uses SQLite quick_check, FTS5 external-content integrity checks and segment optimization.

## Native memory-sensitive kernels (v0.4.0)

Rust owns all data at the FFI boundary. `native/rank.c` validates dense link indices and updates borrowed rank arrays, up to 1,024 edges per call; `native/fingerprint.cpp` sorts borrowed, bounded u64 shingle hashes and counts signed bit votes. No allocation or exception is intended to cross the C ABI. Tests check native boundary rejection, PageRank parity with the Rust reference graph across multiple edge batches, stored SimHash compatibility with multilingual tokens, profile cache sizes, oversized-page rejection and existing end-to-end features. The native code is not formally verified.

SQLite page-cache configuration follows its [PRAGMA cache_size documentation](https://sqlite.org/pragma.html#pragma_cache_size); it is a suggested maximum, not a universal memory cap.
