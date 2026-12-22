# Akṣaya ecosystem architecture · 0.7

One small executable now hosts independent web search, imported-data engines,
a route algorithm, offline utilities and a service catalogue. The architecture
uses interfaces and data provenance rather than calls to proprietary search APIs.
No external providers or heavyweight model dependencies are introduced.

## Start a local demonstration

From `akshaya-search`:

```sh
cargo build --release --locked
cargo run --release --locked -- --memory ultra --db data/demo.sqlite import-pages examples/documents.jsonl
cargo run --release --locked -- --memory ultra --db data/demo.sqlite import-listings examples/listings.jsonl
cargo run --release --locked -- --memory ultra --db data/demo.sqlite import-references examples/references.jsonl
cargo run --release --locked -- --memory ultra --db data/demo.sqlite import-feed examples/news.xml https://example.org/feed en CC0-1.0 1760000000
cargo run --release --locked -- --memory ultra --db data/demo.sqlite import-routes examples/roads.jsonl
cargo run --release --locked -- --memory ultra --db data/demo.sqlite serve
```

Visit http://127.0.0.1:8080/services. All example entries, locations, offers,
source URLs and publications are illustrative fixtures, not real-world search data.
The road graph is synthetic. No automatic Internet requests are needed for this demo.

## Runtime contracts

| Working module | CLI | HTTP |
| --- | --- | --- |
| Service directory | `services` | `/services`, `/api/v1/services` |
| Utility toolkit | `tool base "FF 16 2"` | `/tools`, `/api/v1/tool?tool=base&input=FF%2016%202` |
| Reference library | `reference dictionary "open source"` | `/reference?kind=dictionary`, `/api/v1/reference?kind=dictionary&q=open` |
| Phrasebook | `reference translation hello` | `/api/v1/reference?kind=translation&q=hello&language=en&target=ta` |
| Knowledge | `reference knowledge index` | `/api/v1/reference?kind=knowledge&q=index` |
| Scholarly search | `reference scholar retrieval` | `/api/v1/reference?kind=scholar&q=retrieval` |
| News snapshot search | `reference news open` | `/api/v1/reference?kind=news&q=open` |
| Directions | `route 1 3`, `route-nodes Park` | `/directions`, `/api/v1/route?from=1&to=3`, `/api/v1/route-nodes?q=Park` |

APIs remain read-only, JSON-based and versioned. Imports are CLI-only.
A service manifest lists local/imported implementations separately from planned
components; planned services have no live paths.

### Utilities

Ten explicit tool IDs: `calculate`, `convert`, `text`, `sha256`, `json`,
`url-encode`, `url-decode`, `base`, `color`, `days`. CLI calls and the service
manifest avoid opening a database. No input is evaluated as program code.
Inputs are limited to 2,048 UTF-8 bytes, calculator depth is bounded and
JSON pretty output is capped at 32 KiB. The HTTP GET request itself has a
4,096-byte URI cap including encoding; use CLI for larger or sensitive
inputs. Browser history and shell history can retain input. Units are
physical units only, not live currency conversion.

### Reference schema and feed ingestion

A record is a JSONL object: `id` (stable unique key), `kind` (dictionary,
translation, knowledge, scholar or news), `title`, `text`, `language`,
optional `target_language` (required for translation only), `source_url`,
`license`, `observed_at` (Unix seconds), optional `published_at` (Unix seconds).
Source URL must be HTTP(S), with no credentials. IDs are replaced on update.
Text <=8 KiB, title <=512 bytes, serialized line <=64 KiB; at most 10,000
records per import, committed individually. Remove with `remove-reference ID`.
Every returned result includes provenance; licenses are operator declarations
rather than automatically validated. FTS5 uses weighted BM25 and escaped,
bounded conjunctive words, not raw user FTS syntax. At most 20 records returned.
Unicode tokenization is not a linguistic analyzer and phrasebook lookup is not
machine translation. Research records are not checked against publishers or DOI registries.

`import-feed FILE.xml FEED_URL LANGUAGE LICENSE OBSERVED_UNIX` imports local
RSS 2 or Atom snapshots, up to the selected profile's document size and
200 entries. HTTP(S) item URLs only; no relative-link resolution, DTD,
remote requests or publisher verification. Text is projected as plain text.
Stable IDs are hashed from feed URL and item URL, and reimports update records.
Publication time is not inferred from heterogeneous feed date formats;
the supplied observation timestamp is retained instead. No live fetching,
subscription scheduling, or breaking-news clustering is claimed.

### Routing

`import-routes FILE.jsonl` requires a source metadata record, followed by nodes and directed edges:
```json
{"type":"metadata","source_url":"https://example.org/demo/roads","license":"CC0-1.0","observed_at":1760000000}
{"type":"node","id":1,"name":"Station","lat":11.0,"lon":77.0}
{"type":"node","id":2,"name":"Park","lat":11.001,"lon":77.0}
{"type":"edge","from":1,"to":2,"meters":120}
```
Bidirectional roads require two directed records. The operator must have
permission to import the graph. Source URL, declared license and observation timestamp are returned with routes. The graph is atomically replaced; foreign keys,
positive edge lengths, unique nodes/edges and coordinate ranges are checked.
At most 20,000 nodes, 80,000 edges, 4 KiB per line. Edges stay in SQLite;
Dijkstra streams adjacency per settled vertex and tracks only discovered
distances/predecessors and priority-queue entries. Ultra/low/balanced discover
at most 2,048/8,192/20,000 nodes; heap entries are bounded by the edge cap.
A found path contains at most 512 nodes; longer paths return distance and
`path_too_long` without misleading truncated geometry. `budget_exhausted`
is distinct from `unreachable`. This is shortest supplied distance, not
live navigation, traffic, road access, map tiles, or turn-by-turn guidance.

## Private productivity workspace

The private workspace is a separate CLI and SQLite database for local notes, tasks, events, contacts, deduplicated files, office items and plain-text mail. The search server never opens it. See [workspace documentation](workspace.md) and [office/mail guide](office-mail.md).

## Architecture and expansion plan

```mermaid
flowchart TD
    B[Antariksa or any browser] --> P[Akshaya service directory and v1 API]
    P --> S[Web and vertical search]
    P --> U[Stateless offline toolkit]
    P --> R[Reference and feed search]
    P --> G[Route graph engine]
    S --> D[(Shared SQLite and FTS5)]
    R --> D
    G --> D
    I[Operator imports and crawl scheduler] --> D
    N[Native C and C++ ranking kernels] --> S
    F[Future optional self-hosted services] -. separate authenticated APIs .-> P
```

| Field | Current | Future service boundary |
| --- | --- | --- |
| Discovery | Web, images, videos, articles, shopping, places | Distributed shards, quality/spam controls, media analysis |
| Knowledge | Dictionary, phrasebook, knowledge, scholarly, news snapshots | Licensed datasets, multilingual analysis, entity graph, citations |
| Geospatial | Place radius search and directed routing | OpenStreetMap ingestion, vector tiles, routing profiles, geocoding |
| Productivity | Utility toolkit; local notes, tasks, calendar, contacts, files, office exports and mailbox | Mail (SMTP/IMAP), Calendar (CalDAV), files (WebDAV), document formats |
| Communication | Local contacts and mailbox | Contacts (CardDAV), messaging, federation |
| Identity | Not implemented | Self-hosted accounts, consent, access control, deletion/export |
| Media | Indexed metadata only | Licensed hosting, encoding, subscriptions, moderation |
| Live information | Not implemented | Weather, finance, sports providers with time and licensing |
| AI | Extractive search snippets only | Optional on-device model inference, retrieval, citations, eval |
| Developer/cloud | Local introspection and tool API | Sandboxed compute, storage, observability and quotas |

Keep the small search process free of account, file hosting, media and AI
runtime overhead. Future public or multi-user services need separately
authenticated processes with authorization, quotas, audit, TLS, backup and
abuse prevention before deployment. Never expose this local trusted-operator
prototype as a public multi-user service. Current memory budgets are not
hard RSS limits; benchmark on representative corpora before increasing caps.

## Workstreams

The integration branch remains `akshaya-search`. Focused workstreams start
from this common integration snapshot: `akshaya-tools`, `akshaya-reference`,
`akshaya-feeds`, `akshaya-routing`, `akshaya-platform`, `akshaya-workspace`, `akshaya-vault`. They are development
branches, not independently released or deployed services. Changes flow back
through focused PRs; main is the ecosystem directory.
