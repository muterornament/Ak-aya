# Akṣaya

**One open ecosystem. Independent services. Efficient computing.**

Akṣaya is building open-source alternatives to Google services. The search engine crawls, indexes and ranks pages on your own hardware. Its companion browser, Antarikṣa, uses the same engine to search the web index and runs a separate local workspace for personal data.

The projects share a focus on privacy, modest memory use and self-hosting. We use open standards and published research so contributors can inspect the algorithms and connect services without proprietary search APIs.

[Search engine](https://github.com/muterornament/Ak-aya/tree/akshaya-search) · [Offline Reader](#save-and-search-articles-offline) · [Service roadmap](#service-roadmap) · [Architecture](#unified-architecture) · [Contributing](#contributing) · [License](LICENSE)

**[Search installation, CLI and API guide](https://github.com/muterornament/Ak-aya/blob/akshaya-search/SEARCH.md)** · **[Platform architecture](https://github.com/muterornament/Ak-aya/blob/akshaya-search/docs/platform.md)** · **[Private workspace guide](https://github.com/muterornament/Ak-aya/blob/akshaya-search/docs/workspace.md)** · **[Office and mailbox guide](https://github.com/muterornament/Ak-aya/blob/akshaya-search/docs/office-mail.md)**

## Project status

The integrated **v0.12.0** source lives on [akshaya-search](https://github.com/muterornament/Ak-aya/tree/akshaya-search). It includes a single-node search engine, a service directory, imported reference, news and routing data, and a separate local workspace. Reader adds full-text search across articles saved in Antarikṣa. These prototypes support a single operator. See the [cross-platform build and tests](https://github.com/muterornament/Ak-aya/actions/workflows/search-ci.yml?query=branch%3Aakshaya-search).

### Save and search articles offline

[Download Antarikṣa for Windows x64](https://github.com/muterornament/Antarik-a/releases/download/v0.11.0-preview/Antariksa-0.11.0-windows-x64.zip), extract the ZIP and run `Antariksa.exe`. Akṣaya 0.12 is bundled.

1. Open an HTTP or HTTPS article. Choose **Reader** or press **Ctrl+Shift+Y** to preview its text.
2. Choose **Save offline**. From a new tab, open **Reader** to see your saved articles.
3. Select **Unread** or **Starred**, enter a phrase such as `"memory safety"` and choose **Find**. Add `site:example.org` to restrict results to a source. Use **Focus** to hide the list while reading.

![A Windows test render of the native Reader with a sample astronomy article and searchable reading list](docs/previews/reader-0.11.0.png)

The [local reading index](https://github.com/muterornament/Ak-aya/blob/akshaya-search/docs/workspace.md#offline-reading-list) stores up to 2,000 text snapshots, each capped at 64 KiB. It stays separate from public search and has no HTTP endpoint. The local database is unencrypted. Saved links omit URL queries and fragments, so a source link may reopen a different page.

To measure performance on your computer, run the [Reader benchmark](https://github.com/muterornament/Ak-aya/blob/akshaya-reader/docs/workspace.md#test-the-reader-on-your-hardware) against the bundled engine. It uses a temporary database with English and Tamil articles. The test includes starting the helper for each request.

### Use your workspace in Antarikṣa

Open **Workspace** in [Antarikṣa 0.11.0](https://github.com/muterornament/Antarik-a/releases/tag/v0.11.0-preview) to clip pages into notes, track tasks, edit documents, calculate spreadsheets, present slides or write unsent email drafts. Find searches titles and text, including spreadsheet source cells and slide bullets. Export saved sheets to CSV and saved documents or decks to standalone HTML. The browser talks directly to the bundled Akṣaya executable. Workspace data stays in a separate, unencrypted SQLite file on the device. Read the [native workspace guide](https://github.com/muterornament/Ak-aya/blob/akshaya-search/docs/workspace.md#native-workspace) for storage paths, editing limits, and CLI access.

<details>
<summary>Try Sheets and Slides in the Windows preview</summary>

Extract the ZIP and launch `Antariksa.exe`. Open **Workspace → Sheets**. Enter `12` in A1, `3` in A2 and `=SUM(A1:A2)` in A3. Choose **Calculate** to see 15. Name and save the sheet to enable **Export CSV**. The CSV contains values. Reopen the original sheet to edit its formulas.

![The Sheets editor shows the formula for D4 and a calculated total of 44](docs/previews/office-0.10.1-sheet.png)

In **Workspace → Slides**, enter a deck title and a slide heading. Each line below the heading becomes a bullet. Use **Add** for another slide, **Present** to navigate the deck, or save and choose **Export HTML** for a standalone copy.

![A two-slide field guide in the native editor](docs/previews/office-0.10.1-slides.png)

![Presentation mode with the first slide and navigation controls](docs/previews/office-0.10.1-present.png)

These Windows test renders use fictional records. The current editors use Akṣaya’s own storage format and do not open XLSX or PPTX files.

</details>

## The Akṣaya ecosystem

This repository is the central home for all Akṣaya projects. Each service has (or will have) its own development branch, with **main** serving as the shared directory, architecture reference and eventual integration/release entry point.

### Available services

| Service | Purpose | Development |
| --- | --- | --- |
| [Akṣaya Search](https://github.com/muterornament/Ak-aya/tree/akshaya-search) | Independent crawling, indexing, ranking and web search | **Working prototype** · [CI](https://github.com/muterornament/Ak-aya/actions/workflows/search-ci.yml?query=branch%3Aakshaya-search) |
| [Akṣaya Platform](https://github.com/muterornament/Ak-aya/tree/akshaya-platform) | Unified service catalogue, original UI and versioned REST discovery | Integrated source · local |
| [Akṣaya Tools](https://github.com/muterornament/Ak-aya/tree/akshaya-tools) | Ten offline calculation, conversion and developer utilities | Integrated source · offline |
| [Akṣaya Reference](https://github.com/muterornament/Ak-aya/tree/akshaya-reference) | Dictionary, phrasebook, knowledge and scholarly references | Imported datasets |
| [Akṣaya Feeds](https://github.com/muterornament/Ak-aya/tree/akshaya-feeds) | RSS/Atom snapshots with source attribution | Imported datasets |
| [Akṣaya Routing](https://github.com/muterornament/Ak-aya/tree/akshaya-routing) | Bounded shortest-distance routing and graph provenance | Imported road networks |
| [Akṣaya Reader](https://github.com/muterornament/Ak-aya/tree/akshaya-reader) | Offline article extraction, local full-text search, stars and reading status | [Native Reader](#save-and-search-articles-offline) · [Local protocol](https://github.com/muterornament/Ak-aya/blob/akshaya-search/docs/workspace.md#offline-reading-list) |
| [Akṣaya Workspace](https://github.com/muterornament/Ak-aya/tree/akshaya-workspace) | Notes, tasks, calendar and contacts in an isolated local database | Native notes and tasks · CLI calendar and contacts |
| [Akṣaya Vault](https://github.com/muterornament/Ak-aya/tree/akshaya-vault) | Streaming, hash-deduplicated file storage and verified restore | Local CLI prototype |
| [Akṣaya Office](https://github.com/muterornament/Ak-aya/tree/akshaya-office) | Structured documents, formula spreadsheets and slide decks; static HTML/CSV/text export | Native Docs, Sheets and Slides editors · Office CLI |
| [Akṣaya Mail](https://github.com/muterornament/Ak-aya/tree/akshaya-mail) | Local plain-text mailbox, drafts, folders, EML import/export and full-text search | Native drafts · CLI mailbox · no delivery |

Search already includes a Rust HTTP crawler, robots.txt handling, SQLite FTS5 inverted indexing, BM25, PageRank, anchor-text scoring, exact duplicate detection, a command-line interface, a browser interface and a read-only JSON API. Its scope is a single-node prototype, not global web coverage.

## Memory-first engine

Akṣaya uses disk-streamed PageRank in C, compact C++ SimHash, streaming feeds and selectable SQLite and crawl budgets. The [v0.12 Linux benchmark](https://github.com/muterornament/Ak-aya/actions/runs/51737473343/job/159940374950) measured the search process with 1,000 synthetic documents.

| Profile | SQLite cache target | Peak process RSS | Median query | 95th percentile |
| --- | ---: | ---: | ---: | ---: |
| Ultra | 512 KiB | 5,808 KiB | 1.456 ms | 1.600 ms |
| Low (default) | 2 MiB | 6,440 KiB | 1.505 ms | 1.563 ms |
| Balanced | 8 MiB | 6,468 KiB | 1.467 ms | 1.503 ms |

These results cover a single run of the search benchmark. Live crawls, desktop readers and browser tabs have different memory costs. Cache targets only govern the SQLite cache. See [benchmark and tradeoffs](https://github.com/muterornament/Ak-aya/blob/akshaya-search/docs/memory.md).

## Browser integration

[Antarikṣa](https://github.com/muterornament/Antarik-a) uses its own Rust rendering engine and Slint desktop UI. It runs Akṣaya Search on loopback and uses a private process pipe for personal data. The [Windows preview](https://github.com/muterornament/Antarik-a/releases/tag/v0.11.0-preview) has partial HTML and CSS support. It does not automatically execute website JavaScript.

## Search engine component branches

Akṣaya Search is developed as one integrated Rust/C/C++ engine with an experimental Rattle policy layer. The platform, workspace and reader branches share the v0.12 integration snapshot. Office and mail remain on their v0.11 baseline. Earlier component branches are starting points for development. Changes flow back to `akshaya-search` through focused pull requests. The `main` branch connects the projects and documents their progress.

| Component branch | Responsibility | Current baseline |
| --- | --- | --- |
| [Crawler](https://github.com/muterornament/Ak-aya/tree/akshaya-search-crawler) | HTTP fetching, robots.txt, URL frontier, conditional recrawling | Persistent jobs, sitemaps, same-origin redirects, retry/backoff |
| [Indexer](https://github.com/muterornament/Ak-aya/tree/akshaya-search-indexer) | SQLite FTS index, metadata, file types and deletion | FTS maintenance, integrity checks and document fingerprints |
| [Ranking](https://github.com/muterornament/Ak-aya/tree/akshaya-search-ranking) | BM25, PageRank, link signals and relevance evaluation | SimHash duplicate grouping, host diversity, nDCG/MRR/recall |
| [Query](https://github.com/muterornament/Ak-aya/tree/akshaya-search-query) | Operators, filters, suggestions and spelling correction | Multiword suggestions, indexed-time sort and opt-in synonyms |
| [Language](https://github.com/muterornament/Ak-aya/tree/akshaya-search-language) | Multilingual normalization, transliteration, synonyms and translation | Unicode indexing plus small English synonym set |
| [Rich results](https://github.com/muterornament/Ak-aya/tree/akshaya-search-serp) | Highlighted snippets, sitelinks, related terms, knowledge panels and PAA | Working baseline |
| [Images](https://github.com/muterornament/Ak-aya/tree/akshaya-search-images) | Image metadata, image filters and reverse image discovery | Metadata prototype |
| [Videos](https://github.com/muterornament/Ak-aya/tree/akshaya-search-videos) | Embedded video indexing, transcripts, duration and previews | Metadata prototype |
| [News](https://github.com/muterornament/Ak-aya/tree/akshaya-search-news) | Article metadata, verified publishers and freshness | Article prototype |
| [Local](https://github.com/muterornament/Ak-aya/tree/akshaya-search-local) | Geo-index, maps, business data and directions | Imported place search API and distance ranking; maps planned |
| [Shopping](https://github.com/muterornament/Ak-aya/tree/akshaya-search-shopping) | Product feeds, shopping search and comparisons | Imported product search API and same-currency price comparison |
| [Instant tools](https://github.com/muterornament/Ak-aya/tree/akshaya-search-instant) | Offline arithmetic, conversions, timer, stopwatch; future live tools | Working offline baseline |
| [Privacy](https://github.com/muterornament/Ak-aya/tree/akshaya-search-privacy) | Opt-in local history/collections, accessibility and permitted text previews | Working baseline |
| [Safety](https://github.com/muterornament/Ak-aya/tree/akshaya-search-safety) | SafeSearch, spam and malicious-content controls | Fetch safeguards / planned classification |
| [AI](https://github.com/muterornament/Ak-aya/tree/akshaya-search-ai) | Optional semantic retrieval, question answering and cited AI synthesis | Extractive baseline / planned AI |
| [Rattle](https://github.com/muterornament/Ak-aya/tree/akshaya-search-rattle) | Original Rattle/AnTT resource policies, portable source-body projection and optional proof harness | Four runtime resource policies integrated; formal verification pending |

Read the [Search feature matrix](https://github.com/muterornament/Ak-aya/blob/akshaya-search/docs/feature-matrix.md) for every requested capability, its current implementation limits and candidate open-source integrations. See the [component ownership and merge policy](https://github.com/muterornament/Ak-aya/blob/akshaya-search/docs/components.md).

Search v0.2.0 adds quoted phrases, exclusion and site/filetype/indexed-time filters, corpus-driven autocomplete and typo suggestions, indexed image/video/article metadata, source excerpts, snippets, sitelinks, local history and saved pages, permitted text previews and offline instant tools. Live data, SafeSearch classifiers and full AI summaries remain planned. The browser retains no server-side query history. v0.2.1 adds original Rattle-authored policies for result limits, ranking candidate sizes and crawler frontier limits, used by the Rust runtime; native Rattle proof checking is pending. v0.3.0 adds durable crawl scheduling, bounded sitemap/redirect discovery, retry policy, near-duplicate fingerprints, host diversification, relevance evaluation, query improvements, offline structured place/product ingestion, and index maintenance. Local and shopping engines require licensed operator feeds, and do not provide live maps or prices. [Rattle architecture and build guide](https://github.com/muterornament/Ak-aya/blob/akshaya-search/experimental/rattle/README.md).

### Service roadmap

Links point to existing development branches or repositories. Plain branch names are proposals.

| Service | Intended role | Proposed branch |
| --- | --- | --- |
| **Akṣaya Core** | Shared runtime, configuration, resource budgeting, service discovery and integration contracts | `akshaya-core` |
| **Akṣaya Accounts** | Unified sign-in, identity, permissions and account management | `akshaya-accounts` |
| **Akṣaya Gateway** | Shared service routing, authenticated APIs and request limits | `akshaya-gateway` |
| **Akṣaya Images** | Independent image indexing and discovery | `akshaya-images` |
| **Akṣaya Maps** | Open geographic data, map rendering, geocoding and routing | `akshaya-maps` |
| **Akṣaya Mail** | Standards-based email, mailbox management and webmail | [akshaya-mail](https://github.com/muterornament/Ak-aya/tree/akshaya-mail) |
| **Akṣaya Drive** | File storage, synchronization, sharing and versioning | `akshaya-drive` |
| **Akṣaya Office** | Documents, spreadsheets and presentations | [akshaya-office](https://github.com/muterornament/Ak-aya/tree/akshaya-office) |
| **Akṣaya Calendar** | Scheduling, reminders and calendar synchronization | `akshaya-calendar` |
| **Akṣaya Contacts** | Address books and contact synchronization | `akshaya-contacts` |
| **Antarikṣa** | Independent Rust browser with local Akṣaya Search | [Browser repository](https://github.com/muterornament/Antarik-a) |
| **Akṣaya Video** | Video publishing, discovery and adaptive streaming | `akshaya-video` |
| **Akṣaya News** | News aggregation, source discovery and topical search | `akshaya-news` |
| **Akṣaya Photos** | Local and hosted photo libraries and search | `akshaya-photos` |
| **Akṣaya Translate** | Local and hosted multilingual translation | `akshaya-translate` |
| **Akṣaya Scholar** | Research papers, scholarly metadata and citations | `akshaya-scholar` |
| **Akṣaya AI** | Optional local and hosted AI, models and model-serving interfaces | `akshaya-ai` |
| **Akṣaya DNS** | Standards-based DNS resolution and caching | `akshaya-dns` |
| **Akṣaya Cloud** | Self-hosted and distributed compute, storage and deployment tools | `akshaya-cloud` |
| **Akṣaya Meet** | Audio, video meetings and real-time collaboration | `akshaya-meet` |
| **Akṣaya Portal** | Unified service dashboard and navigation | `akshaya-portal` |

The roadmap names below describe **future complete services**, not shipped network services. Some capabilities now have local prototypes through the branches above (portal, routing, news snapshots, reference library, calendar, contacts, file storage, office exports and local mail). Full synchronization, authentication, hosting and live data remain planned.

## Unified architecture

The intended architecture allows each service to run independently while participating in the same ecosystem through versioned interfaces. Search should continue to work without requiring accounts, AI, cloud infrastructure or other optional services.

```mermaid
flowchart TB
    U[Users and external applications] --> P[Akṣaya Portal - local catalogue]
    U --> G[Akṣaya Gateway - planned]
    P --> G
    G --> S[Akṣaya Search - prototype]
    G --> I[Images / Maps / News / Scholar]
    G --> W[Mail / Drive / Office / Calendar / Contacts]
    G --> M[Video / Photos / Meet]
    G --> A[Translate / AI]
    G --> ID[Accounts - planned]
    S -. optional integration .-> C[Akṣaya Core - planned]
    I -.-> C
    W -.-> C
    M -.-> C
    A -.-> C
    ID -.-> C
    C --> H[Local hardware or Akṣaya Cloud - planned]
```

The full gateway and distributed system remain a **target architecture**. The current deployment has a standalone search server and local service catalogue, separate from a private workspace database accessed by the CLI and the native desktop editors.

### Shared service contracts

- **Identity:** interoperable authentication and authorization, with optional anonymous access where appropriate. Use established protocols such as OAuth 2.0 and OpenID Connect rather than inventing new cryptography.
- **APIs:** versioned HTTP interfaces, machine-readable schemas, consistent errors and health endpoints. Internal transport may evolve to gRPC or asynchronous events where justified.
- **Data:** service-owned storage; explicit import/export and portable formats. Users own their data, with no mandatory cross-service tracking.
- **Integration:** opt-in connections through the gateway; a portal can discover installed services and present a common navigation experience.
- **Security:** least-privilege permissions, separate service identities, encrypted transport for deployed services, secrets outside source code, vulnerability checks and clear trust boundaries.
- **Compatibility:** independent release versions and integration tests before a unified distribution is declared working.

## Engineering principles

| Principle | Approach |
| --- | --- |
| Resource efficiency | Measure CPU time, peak memory, disk usage, bandwidth, latency and power consumption under repeatable workloads. |
| Efficient hardware use | Bounded concurrency, adaptive scheduling, memory-mapped or disk-backed structures, caching and compression where justified. |
| Portability | Target x86-64 and ARM64 on Linux, Windows and macOS where service requirements permit; evaluate constrained machines and additional architectures. |
| Modularity | Install only the services needed; avoid mandatory heavyweight stacks and unnecessary background processes. |
| Privacy | Data minimization, independent search indexes, no required tracking or proprietary API dependency. |
| Open standards | Favor interoperable protocols, open specifications and portable data formats. |
| Reliability | Reproducible builds, tests, benchmarks, dependency review and clearly documented limitations. |
| Accessibility | Lightweight, responsive, accessible original interfaces, including low-bandwidth usage. |

These are engineering goals; resource and platform claims must be backed by tests and benchmarks. Akṣaya does not yet claim equivalent coverage, performance or features to established global-scale services.

## Technology direction

| Technology | Role |
| --- | --- |
| **Rust** | Primary systems, network, search, storage and service implementation language |
| **Rattle (Anthropic)** | Implemented source-level resource policies with AnTT contracts; portable runtime tested, native proof checking experimental |
| **C / C++** | Primary native performance kernels: C streamed PageRank and SQLite, C++ compact SimHash; optional further hardware-specific optimization |
| Python | Research, scripts, data analysis and machine-learning experimentation |
| HTML / CSS / JavaScript / TypeScript | Lightweight and accessible user interfaces |
| SQL and embedded storage | Durable structured data and indexes where appropriate |
| WebAssembly / GPU compute | Optional portable computation and accelerated workloads where beneficial |

Dependencies should be selected based on reliability, maintenance, license compatibility and measured resource costs. Rust remains the safe ownership and orchestration foundation alongside native C/C++ kernels. The initial Rattle resource policies are integrated into Search through same-source Rust-compatible function bodies; the optional upstream proof build has not yet been verified. Hardware acceleration remains planned.

## Development strategy

```text
main                         Ecosystem hub and integration reference
 ├── akshaya-search          Working independent search prototype
 ├── akshaya-core            Planned shared contracts and runtime
 ├── akshaya-accounts        Planned identity service
 ├── akshaya-gateway         Planned service integration
 └── akshaya-*               Future independent services
```

- Maintain the main README as the authoritative directory of actual branches, service status and integration plans.
- Implement each service on its corresponding branch, with dedicated documentation, tests, resource benchmarks and CI.
- Use feature branches and pull requests within each service branch. Do not force-push or automatically merge unrelated service trees.
- As services mature, publish versioned artifacts from their respective branches; maintain a deployment manifest and compatible API specifications on main.
- Eventually integrate tested service versions into one optional distribution. Branches alone do not create a unified running application; versioned contracts and deployment tests are required.

## Development phases

1. **Search foundation** — extend the working crawler, ranking and persistent index; add evaluation, recrawling and multilingual search.
2. **Shared foundation** — implement Core, Accounts and Gateway; establish API contracts, resource profiles and service health checks.
3. **Discovery and knowledge** — Images, News, Scholar, Maps and Translate.
4. **Personal productivity** — Drive, Mail, Office, Calendar, Contacts and Photos.
5. **Communication and intelligence** — Video, Meet, AI and Browser.
6. **Infrastructure and unity** — DNS, Cloud and Portal; integrated security, deployment and cross-service testing.

Phases are proposed priorities, not delivery dates. Individual services may progress in parallel once the relevant interfaces are stable.

## Getting started

To run the currently available search engine:

```sh
git clone -b akshaya-search https://github.com/muterornament/Ak-aya.git
cd Ak-aya
cargo build --release --locked
cargo run --release -- serve
```

Open http://127.0.0.1:8080/services for the service catalogue. An initially empty index needs crawling before it returns results; see the [Search documentation](https://github.com/muterornament/Ak-aya/tree/akshaya-search#quick-start) for seed and crawler commands.

For planned services, consult the roadmap before starting development. The main branch currently documents the project rather than providing a unified executable.

## Research and inspiration

Akṣaya draws inspiration from publicly documented information retrieval, networking, distributed systems, multimedia and hardware-efficiency research, including the original PageRank research, open standards and independently implemented algorithms. The project is not affiliated with Google and does not claim access to its private production algorithms, data or infrastructure. Designs and branding are original to Akṣaya.

## Contributing

- Read the relevant service README and architecture documentation.
- Create or select the appropriate service branch before starting work.
- Submit small, reviewable changes; include runnable code and test evidence.
- Document security boundaries, data sources and resource measurements.
- Keep service status and branch links in this README accurate.
- Report bugs and propose new services through [GitHub Issues](https://github.com/muterornament/Ak-aya/issues).

## License

Akṣaya is licensed under the [MIT License](LICENSE). Third-party libraries, datasets, models and other resources retain their respective licenses.

---

**Akṣaya — building an independent and united open-source digital ecosystem.**
