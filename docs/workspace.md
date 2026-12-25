# Akṣaya personal workspace (local prototype)

The search service stays separate from the private workspace. The workspace is
a local single-operator application, not a cloud account, calendar server or web mail
system. It uses a different SQLite database with its own application ID; each
database refuses to open the other. The HTTP search server provides no
workspace routes. SQLite files, exports and backups are **not encrypted**; use
a private OS account/directory and disk encryption when needed. On Unix newly
created databases and restored files use mode 0600. File deletion is logical,
not a guarantee of forensic erasure. No passwords, credentials or real user
data should be checked into Git.

## Commands

Run from this branch, using stable Rust:

```sh
cargo build --release --locked
cargo run --release --locked -- workspace --help
cargo run --release --locked -- workspace data/personal.sqlite put examples/note.json
cargo run --release --locked -- workspace data/personal.sqlite put examples/task.json
cargo run --release --locked -- workspace data/personal.sqlite put examples/event.json
cargo run --release --locked -- workspace data/personal.sqlite put examples/contact.json
cargo run --release --locked -- workspace data/personal.sqlite search engineering
cargo run --release --locked -- workspace data/personal.sqlite agenda 1760000000 1761000000
cargo run --release --locked -- workspace data/personal.sqlite list all
cargo run --release --locked -- workspace data/personal.sqlite check
```

The samples are fictional. Import JSON files individually. The same command
accepts a revision argument (0=create, expected positive revision=update);
read `get ID` before editing. `delete ID EXPECTED_REVISION` rejects stale edits.
Notes, tasks, calendar events and contacts share an FTS5 index with bounded
search results. Tasks use optional `due_at` and `done`; events require start
(`due_at`) and end (`end_at`) UTC Unix seconds. Agenda returns up to 100 overlapping
events and pending tasks due in the half-open interval. Contacts support name,
email, phone and notes. These fields do not send mail or validate email ownership.
No recurrence, timezone conversion, reminders, or cross-device sync yet.

`workspace DB export` streams JSONL metadata and text, but does not include file
content. For a complete backup, close all processes using the database and copy
the SQLite file and any journal together. New record imports have 16 KiB body
and 256-byte title limits, up to 10,000 records; SQLite cache target 512 KiB.
The 65,536-page target cap limits normal 4 KiB-page databases to about 256 MiB
(on-disk, not resident memory). SQLite temporary data and journals may be larger.

## File storage

```sh
cargo run --release --locked -- workspace data/personal.sqlite file-add examples/note.json
cargo run --release --locked -- workspace data/personal.sqlite file-list
cargo run --release --locked -- workspace data/personal.sqlite file-verify 1
cargo run --release --locked -- workspace data/personal.sqlite file-get 1 restored-note.json
cargo run --release --locked -- workspace data/personal.sqlite file-remove 1
```

Regular files up to 32 MiB are streamed in 32 KiB chunks, stored in SQLite
and hashed using SHA-256. Identical contents reuse one final data object.
A provisional copy exists during import, so deduplication may still require
temporary free disk space. Each file has independent metadata; removing its
last reference removes the content object. Exports verify the hash and length,
never overwrite existing destinations, and remove partial outputs on failure.
The source file should not be modified while importing. No public file upload,
remote sharing, automatic file indexing, encryption, or virus scanning.

## Future boundaries

The workspace can later become a separate authenticated service, adding CalDAV/CardDAV, WebDAV or compatible storage protocols,
with TLS, authentication, quotas and synchronization. None of those network
features are implied by the local CLI. The search process need not load a
workspace database, personal index, files or any future AI runtimes.

## v0.9 extensions

See [office and mailbox](office-mail.md) for local documents, spreadsheets, slide decks and mail commands. These use the same private database; the search server has no access.

## Native workspace

Antarikṣa 0.11 uses the same local executable and database format. Its **Workspace**
panel stores personal data in `AntariksaRust/personal.sqlite` under LOCALAPPDATA
on Windows or XDG_DATA_HOME (default `~/.local/share`) on Linux. Point the CLI
at this path to use the same data. Extracting a ZIP does not import sample records.
The database is unencrypted. Only use a trusted local executable and directory.

`akshaya-search workspace DB desktop` reads one UTF-8 JSON request up to 512 KiB
on stdin, then exits. Close stdin to finish the request. Success writes one JSON
value to stdout. Errors use stderr and a nonzero exit code. No HTTP endpoint is
installed. Example requests for separate invocations follow.

```jsonl
{"op":"save","item":{"section":"note","title":"Reading","body":"Rust ownership"}}
{"op":"list","section":"note","query":"own","offset":0}
{"op":"open","section":"note","id":"REPLACE_WITH_ID"}
{"op":"save","item":{"section":"note","id":"REPLACE_WITH_ID","revision":1,"title":"Reading","body":"Revised"}}
```

* Sections are `note`, `task`, `document`, `sheet`, `deck`, and `draft`. New items omit the ID and
  revision. Updates require the returned ID and revision. Stale changes fail.
* List returns up to 24 summaries in descending update time, an offset, and a
  `more` flag. Increment offset by 24 for the next page. Searches use up to 16
  space-separated literal prefixes and 512 UTF-8 bytes. Empty queries list all.
  FTS5 indexes titles, paragraphs, raw cells and slide text when upgrading an existing
  workspace. This can take extra time and disk space on the first open.
* Tasks accept `done` and preserve existing due times. Plain documents use one
  paragraph per LF line, up to 128 paragraphs of 8192 bytes each. Use the
  Office CLI for paragraphs with embedded line breaks.
* Drafts require `from` and `to` with simple ASCII addresses. The title is the
  ASCII subject. There is no send operation. Inbox, archive and trash remain
  outside this interface. See [mail limits](office-mail.md).

### Spreadsheet and slide requests

```jsonl
{"op":"calculate","cells":[["12","3","=SUM(A1:B1)"]]}
{"op":"save","item":{"section":"sheet","title":"Budget","content":{"kind":"spreadsheet","cells":[["12","3","=SUM(A1:B1)"]]}}}
{"op":"save","item":{"section":"deck","title":"Launch","content":{"kind":"presentation","slides":[{"title":"Plan","bullets":["Build","Test"]}]}}}
{"op":"export","section":"sheet","id":"REPLACE_WITH_ID","revision":1,"format":"csv"}
```

Calculate returns a `values` grid and creates no Office record. The editor
keeps formulas intact when saving. Find matches raw cells, including formulas,
and the text of slide titles and bullets. The index upgrade runs in a single
transaction on first use. Back up the closed workspace before upgrading,
especially if the disk or workspace is near its quota.

Use `html` for saved documents or decks and `csv` for saved sheets.
Exports are unencrypted. The reply contains a path to the file under
`Exports` beside the database. Each ID, revision and format gets one filename.
The command rejects stale revisions and never overwrites an existing export.
Use the CLI for a custom destination, JSON, and multiline cells or bullets.
See [Office formats and formulas](office-mail.md) for the full limits.

## Offline reading list

Open **Reader** in Antarikṣa 0.11, review the extracted text, and choose
**Save offline**. The reader uses the personal workspace database. The index
stores text, titles and hosts separately from the public search index. It
never fetches a URL. The saved source omits query parameters and fragments,
so opening the original may lead to a different page. The title, URL path and
text may still contain personal information. The database is unencrypted.

`workspace DB desktop` accepts one JSON request on standard input per run.
The following examples use a fictional source and assume the first saved ID is 1.

```jsonl
{"op":"reading","request":{"action":"save","source":"https://example.org/guide","title":"Guide","body":"Rust memory safety","clipped":false}}
{"op":"reading","request":{"action":"list","query":"site:example.org \"memory safety\"","filter":"unread","offset":0}}
{"op":"reading","request":{"action":"open","id":1}}
{"op":"reading","request":{"action":"mark","id":1,"revision":1,"starred":true,"finished":false}}
{"op":"reading","request":{"action":"remove","id":1,"revision":2}}
```

Use returned IDs and revisions for changes. Saved text is immutable. Saving an
identical source, title, text and clipping flag reuses its ID and keeps its flags.
Changed text creates a separate snapshot. Removing a snapshot deletes its index
entry. Deletion is logical and cannot guarantee forensic erasure.

* Limits are 2,000 snapshots per database, 64 KiB of UTF-8 text per snapshot,
  512 bytes per title and the existing database quota. The list returns 12
  summaries per page. Advance the offset by 12 if `more` is true.
* Filters are `all`, `unread` and `starred`. Empty queries show newest first.
  Text queries use the same query compiler as web search, ranked by BM25
  with extra weight for titles. Try `intitle:rust`, `site:example.org`,
  `"memory safety" -unsafe`, `borrow*`, `inurl:guide`, or `sort:recent`.
  `after:`, `before:` and `past:` refer to the time saved, in UTC.
* The workspace integrity check includes the reading index. The original
  JSONL export excludes reading snapshots. Back up the closed database.

### Test the Reader on your hardware

The `akshaya-reader` branch includes a Python 3.8+ standard-library
[benchmark](../tools/benchmark_reader.py). The executable and index are Rust
and SQLite. Python is only needed to drive this test. From the repository root
on that branch, run the following commands on Linux or macOS.

```sh
cargo build --release --locked
python3 tools/benchmark_reader.py target/release/akshaya-search --count 2000
```

On Windows, use the same build command and then run
`py -3 tools/benchmark_reader.py target/release/akshaya-search.exe --count 2000`.
You can also point the script at the engine in the extracted browser preview.

The script creates a temporary database, writes synthetic English and Tamil
text, and opens a new process for every request just as the browser does.
It uses no network or personal data. The JSON output reports database files
on disk after the initial saves, total time for those saves and median and
95th percentile times for 20 first-page searches. Each search matches every
article. Timings include process startup and JSON parsing. Browser rendering
and public web search are outside this measurement.

Omit `--count` for a quick 100-article check. A full run also checks refusal
of a 2,001st article. Both runs check pagination, clean source URLs, duplicate
saves, star and read state, stale deletes, and removal from search. A failed
check exits with an error. The temporary database is discarded at exit.
