# Architecture and public research

## Pipeline

```text
Trusted operator seed -> origin-scoped frontier -> robots policy -> bounded HTTP fetch
  -> HTML text/link extraction -> transaction -> SQLite pages + FTS5 + link graph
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

The single-worker crawler has a 1 MiB response cap (512 KiB for robots), 128 KB extracted text, 64 links per page, five discovery hops, a frontier limit of up to 20,000 URLs and a configurable delay of 0.5–60 seconds. A request timeout limits slow responses. SQLite has an approximately 8 MiB page-cache target and maximum page count of 262,144 (about 1 GiB at 4 KiB per page). This is not a hard process-memory or disk quota: SQLite WAL, OS cache, parser allocations, graph rebuild and dependencies add overhead. Link-graph rebuilding is O(V+E) per iteration, and it may become expensive as the corpus grows.

## Current limitations

- Sequential and single-origin per crawl; no recursive redirects, sitemap parser, JavaScript rendering, authentication or recrawl automation.
- Only HTML; UTF-8 lossy decoding, no charset detection. Does not honor canonical tags or HTTP conditional requests yet.
- Robots rules are fetched for each crawl and stop on unexpected status or redirects. A blocked URL already indexed may remain until explicitly removed by maintenance. Site owners should be given a deletion workflow before public service deployment.
- Exact extracted-text hashing, not near-duplicate clustering. Incoming links to deduplicated pages are not remapped.
- Link analysis is vulnerable to link spam without quality controls. Crawl breadth and tokenization can bias relevance. No user profiling, AI summaries, paid results or proprietary models.
- The API is intended for local development, not hostile public deployment. Add TLS, authentication if appropriate, rate limiting, connection limits, resource isolation, moderation and data governance before deploying publicly.
- The engine is not yet globally distributed and does not promise Google-equivalent ranking, scale, quality or hardware savings. Benchmark real corpora before claiming performance.
