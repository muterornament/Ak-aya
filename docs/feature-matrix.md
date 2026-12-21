# Modern search feature matrix

This is a living checklist. "Baseline" means implemented for the independently crawled corpus or within the local browser, not a claim of global web coverage.

| Requested feature | Status / boundary |
| --- | --- |
| Autocomplete | Baseline: index vocabulary prefix range, frequency-ordered within a bounded candidate set; browser datalist and JSON endpoint, no query tracking. No popularity/trends collection yet. |
| Spell correction | Baseline: bounded two-prefix corpus candidates + stack-based Unicode optimal string alignment (including transpositions); suggests short multiword typos, not automatic rewrites. |
| Synonyms and semantic search | Partial: opt-in small curated English synonym set; multilingual thesauri, embedding retrieval and hybrid reranking planned. |
| Natural language questions | Partial: simple what-is/who-is/define prefixes yield labeled source excerpts; no fact verification or conversational QA. |
| Multilingual/transliteration | Partial: Unicode FTS5, queries preserve Unicode marks; language-specific segmentation and phonetic Tamil/Hindi transliteration, translation and detection planned. |
| Exact phrase, inclusion/exclusion, site | Baseline: quoted phrase, +term, -term, host and subdomain filters. Positive terms all required by default; explicit match:any, intitle:, inurl: and filter-only web search. |
| File type | Baseline: indexed HTML and plain text (html/txt). PDF, office and other formats need parsers and permissions. |
| Dates and time | Baseline: date ranges via after:/before:, time windows via past:hour/day/week/month/year, using indexing time in UTC, not publication time. |
| SafeSearch | Planned: content classifiers and age-aware policy. No external media previews by default is a privacy measure, not SafeSearch. |
| Dynamic snippets | Baseline FTS5 query snippets generated only after ranking/page selection, with escaped highlighted spans; honor nosnippet. |
| Featured snippets | Partial source excerpt for simple questions; clearly labeled, not a factual answer. |
| Knowledge graph | Planned: entity reconciliation, licensed facts, provenance and updates. |
| Sitelinks | Baseline top web result links to up to three indexed same-host destinations. |
| People Also Ask | Planned: licensed or locally generated question corpus, deduplicated and relevance-tested. |
| Related searches | Partial: related indexed prefix terms, no behavioral profiles. |
| Image search | Baseline searchable image label/source metadata and known dimensions; remote image loading disabled. Minimum dimensions and aspect filters available. Color filters, reverse search, safe thumbnails planned. |
| Video search | Baseline searchable embedded video URL/label metadata. Minimum dimensions and aspect filters when metadata is available. Preview, transcripts, duration and media analysis planned. |
| News | Partial article metadata tab using self-declared HTML metadata; verified publishers, publication-date ordering and breaking topics planned. |
| Maps and local | Partial: operator-supplied geotagged listings, FTS and great-circle distance API and manual-coordinate browser form. Geocoding, map rendering, routing and licensed providers planned. |
| Shopping | Partial: operator-imported feeds with source/time and same-currency price sorting and browser results page. Live stock, prices, reviews and provider connectors planned. |
| Calculator/units | Baseline bounded arithmetic parser and offline length, mass, time, Celsius/Fahrenheit conversions. Live currency rates planned. |
| Weather, dictionary, live trackers | Planned provider connectors. Source timestamps, access terms and attribution mandatory. |
| Timers, stopwatch, color picker | Baseline interactive browser utilities, local execution; timer is tab-scoped, no background alarms guarantee. |
| History and collections | Baseline optional browser-local history and saved pages, enable/disable/clear. Named folders, sync and import/export planned. |
| Dark mode and accessibility | Baseline system dark theme, semantics, keyboard focus and responsive layout. Screen-reader audit still needed. |
| Cache preview | Baseline up to 1,000 characters of indexed text when permitted; excludes noarchive/nosnippet/noindex. Old entries without metadata have no preview. Not a full archive. |
| AI overview | Planned optional cited synthesis, retrieval, grounded evaluation and explicit model/resource limits. |

## Open-source integrations

These are candidate integrations, not bundled or represented as implemented.

| Upstream | Use / approach |
| --- | --- |
| [SQLite FTS5](https://sqlite.org/fts5.html) | Already integrated via rusqlite: embedded disk-backed inverted indexes, BM25, snippets, corpus vocabulary. |
| [robotstxt](https://docs.rs/robotstxt/) / [Google's matcher](https://github.com/google/robotstxt) | Already integrated Rust port of Google's published robots matcher. |
| [Tantivy](https://github.com/quickwit-oss/tantivy) | Candidate MIT Rust search library for larger segmented indexes; benchmark vs SQLite before migrating. |
| [Common Crawl](https://commoncrawl.org/) | Candidate corpus ingestion; verify data rights, content provenance and responsible crawl policy. |
| [Nominatim](https://nominatim.org/) / [OpenStreetMap](https://www.openstreetmap.org/) | Candidate separately deployed geocoding and OSM data; observe ODbL obligations, attribution, API policies and software licenses. |
| [Open-Meteo](https://github.com/open-meteo/open-meteo) | Candidate separate weather service, AGPL software; hosted API terms and dataset licenses differ. |
| [Wikidata](https://www.wikidata.org/) | Candidate structured entity source; preserve provenance and verify terms for each dataset. |
| [ONNX Runtime](https://github.com/microsoft/onnxruntime) | Candidate optional model runtime; evaluate CPU cost, model licenses and citations. |

Integrate upstream projects as version-pinned dependencies or isolated services, not unchecked copied repositories. Review licenses and source notices, resource costs and API/data terms separately. This branch deliberately remains usable without any third-party live lookup or hosted search API.

## Resource and quality targets

The crawler remains one origin/worker per crawl, uses bounded HTTP bodies and request delay, pins validated DNS, refuses redirects, and sends stored ETag/Last-Modified validators to reduce repeated bandwidth. A 304 reuses stored outgoing links without rewriting page content. The persistent index uses bounded FTS candidates, 32 media records per page and no always-running ML model. These are design budgets, not measured hard process resource limits. Run benchmarks on representative corpora before enabling a new backend or model.
