# Search development branches

All component branches are workstreams derived from the integrated `akshaya-search` branch. Each starts with the same runnable engine and shared contracts. Changes should be submitted as focused PRs to `akshaya-search`, not directly to the ecosystem `main` branch. Component branches are not separate running services; this avoids fragmented indexes, duplicated dependencies and disconnected search experiences.

| Branch | Scope | Current baseline |
| --- | --- | --- |
| [akshaya-search-crawler](https://github.com/muterornament/Ak-aya/tree/akshaya-search-crawler) | Crawling, frontier, robots, conditional HTTP, discovery | Persistent scheduler, bounded sitemaps, same-origin redirects, retries and low-memory crawl budgets |
| [akshaya-search-indexer](https://github.com/muterornament/Ak-aya/tree/akshaya-search-indexer) | Storage, indexing, metadata, content formats and previews | FTS5 HTML/text, media, listing index, integrity maintenance and selectable cache targets |
| [akshaya-search-ranking](https://github.com/muterornament/Ak-aya/tree/akshaya-search-ranking) | BM25, PageRank, quality evaluation and ranking signals | BM25, C streamed PageRank, C++ SimHash, diversity and nDCG/MRR/recall evaluation |
| [akshaya-search-query](https://github.com/muterornament/Ak-aya/tree/akshaya-search-query) | Operators, search suggestions, spell correction, filters | Operators, multiword correction, opt-in synonym expansion |
| [akshaya-search-language](https://github.com/muterornament/Ak-aya/tree/akshaya-search-language) | Language detection, normalization, transliteration, translation, synonyms | Unicode foundation, opt-in English synonym set; advanced processing planned |
| [akshaya-search-serp](https://github.com/muterornament/Ak-aya/tree/akshaya-search-serp) | Rich results, snippets, sitelinks, related search, featured answers, knowledge graph | Highlighting, indexed sitelinks, related terms, labeled source excerpts |
| [akshaya-search-images](https://github.com/muterornament/Ak-aya/tree/akshaya-search-images) | Image indexing, dimensions, visual filters, reverse search | Image URL/alt metadata search, no external preview fetch |
| [akshaya-search-videos](https://github.com/muterornament/Ak-aya/tree/akshaya-search-videos) | Video search, duration, previews, transcripts | Embedded video URL/label metadata search |
| [akshaya-search-news](https://github.com/muterornament/Ak-aya/tree/akshaya-search-news) | News, freshness, source verification, topic clusters | Article metadata tab (not verified news) |
| [akshaya-search-local](https://github.com/muterornament/Ak-aya/tree/akshaya-search-local) | Maps, business discovery, directions and geographic search | Imported place index and distance search API; maps/providers planned |
| [akshaya-search-shopping](https://github.com/muterornament/Ak-aya/tree/akshaya-search-shopping) | Product feeds, price comparison, availability and reviews | Imported product index and currency-scoped price sorting; live feeds planned |
| [akshaya-search-instant](https://github.com/muterornament/Ak-aya/tree/akshaya-search-instant) | Calculator, converter, weather, trackers, dictionary, timers | Offline math/unit conversions + timer, stopwatch, color picker UI |
| [akshaya-search-privacy](https://github.com/muterornament/Ak-aya/tree/akshaya-search-privacy) | Privacy, settings, accessibility, history, collections and page previews | Local opt-in history/saving, dark theme, previews respecting directives |
| [akshaya-search-safety](https://github.com/muterornament/Ak-aya/tree/akshaya-search-safety) | SafeSearch, malicious URL and spam mitigation, auditability | Fetch safeguards and no automatic external media requests; classification planned |
| [akshaya-search-ai](https://github.com/muterornament/Ak-aya/tree/akshaya-search-ai) | Semantic retrieval, QA, AI overview and citations | Labeled extractive previews; AI models and grounded generation planned |
| [akshaya-search-rattle](https://github.com/muterornament/Ak-aya/tree/akshaya-search-rattle) | Rattle and AnTT policies, portable body projection, optional proof build | Runtime policy source integrated and tested; proof build unvalidated |

The v0.5.0 integrated engine adds bounded pagination, staged snippets, field queries, atomic crawl metadata and corpus ingestion. Component branches can be fast-forwarded to the tested integrated snapshot. The native C/C++ kernels and low-memory profiles are common infrastructure, not independently deployed services.

## Ownership and merge policy

- Crawler owns `src/crawler.rs`: stay within trusted crawl scope, respect site directives and request budgets, never introduce user-triggered unrestricted server fetches.
- Indexer owns `src/index.rs` and `src/catalog.rs`: durable schema migrations, data provenance, deletion and deduplication.
- Ranking owns relevance evaluation and score functions in the index; changes need corpus tests, resource and ranking measurements.
- Query/language own `src/query.rs`, corpus-vocabulary API, and language experiments; never inject raw query syntax or silently rewrite user queries.
- SERP and verticals own presentation/API contracts in `src/web.rs` and metadata extensions; unsupported domains are not shown as live results.
- Instant owns `src/instant.rs` and new provider adapters; local tools should work offline and live responses must carry source/time.
- Privacy and safety own opt-in browser storage, content controls, network safeguards and tests; default privacy is preserved.
- Rattle owns deterministic bounded policy functions under `experimental/rattle/` and their formal contracts; no unproved code is used as a production verification boundary. Keep Cargo builds portable and check proof status independently.
- AI owns opt-in model adapters and evaluation; cite indexed sources, do not fabricate answers, and make model cost/budgets explicit.

Component workstreams share code and sometimes touch the same modules. Open focused pull requests, review conflicts, and periodically sync with `akshaya-search`. The automatic full CI matrix runs on the integration branch and pull requests to it. Avoid creating a complete build matrix for each initially identical branch.


## Additional ecosystem workstreams

| Branch | Scope |
| --- | --- |
| [akshaya-platform](https://github.com/muterornament/Ak-aya/tree/akshaya-platform) | Shared service directory, discovery contracts, unified UI and APIs |
| [akshaya-tools](https://github.com/muterornament/Ak-aya/tree/akshaya-tools) | Stateless offline utility runtime |
| [akshaya-reference](https://github.com/muterornament/Ak-aya/tree/akshaya-reference) | Dictionary, phrasebook, knowledge and scholarly metadata |
| [akshaya-feeds](https://github.com/muterornament/Ak-aya/tree/akshaya-feeds) | Licensed RSS/Atom import and news index |
| [akshaya-routing](https://github.com/muterornament/Ak-aya/tree/akshaya-routing) | Directed graph storage, distance routing and future geospatial work |
| [akshaya-workspace](https://github.com/muterornament/Ak-aya/tree/akshaya-workspace) | Private notes, tasks, events and contacts |
| [akshaya-vault](https://github.com/muterornament/Ak-aya/tree/akshaya-vault) | Streaming content-addressed local file storage |
| [akshaya-office](https://github.com/muterornament/Ak-aya/tree/akshaya-office) | Structured documents, spreadsheets and slide decks |
| [akshaya-mail](https://github.com/muterornament/Ak-aya/tree/akshaya-mail) | Local mailbox, drafts, FTS search and EML |

See [platform architecture](platform.md) and [workspace](workspace.md) for interfaces, import schemas, budgets and planned service boundaries.
