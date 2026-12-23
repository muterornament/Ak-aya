# Akṣaya office and mailbox · v0.11

The new services run in the existing private workspace database. They are
available through the CLI and native Antarikṣa editors, separate from the public search HTTP process. No new Rust
dependencies, network mail listeners, office-suite runtimes or background
services are needed. The database and exports are unencrypted; keep them in a
private local directory and do not commit real data.

## Office documents, spreadsheets and presentations

```sh
cargo build --release --locked
cargo run --release -- workspace data/personal.sqlite office --help
cargo run --release -- workspace data/personal.sqlite office put examples/office-document.json
cargo run --release -- workspace data/personal.sqlite office put examples/office-sheet.json
cargo run --release -- workspace data/personal.sqlite office put examples/office-slides.json
cargo run --release -- workspace data/personal.sqlite office list all
cargo run --release -- workspace data/personal.sqlite office export demo-report html report.html
cargo run --release -- workspace data/personal.sqlite office export demo-budget csv budget.csv
cargo run --release -- workspace data/personal.sqlite office export demo-slides html slides.html
```

Each item has an ID, title, tagged content and revision. Use `office get ID`
to retrieve the record and `office put FILE.json EXPECTED_REVISION` to edit an
existing item. The editable JSON is the nested `item` object from the get
response, not the outer revision metadata. A JSON export produces that
editable object. A new ID requires revision 0. Deletes also require the
current revision. Exports create a new file and refuse to overwrite existing
paths.

| Format | Current functionality |
| --- | --- |
| Document | Ordered text paragraphs; text, standalone HTML or JSON export |
| Spreadsheet | 128 rows × 32 columns, 256 UTF-8 bytes per cell; CSV/HTML values and JSON formula-preserving export |
| Presentation | Up to 64 slides, titles and bullets; standalone, print-friendly HTML or JSON export |

The spreadsheet implements a bounded recursive-descent parser for arithmetic
(`+`, `-`, `*`, `/`, parentheses, unary signs), A1 references and
`SUM(A1:B2)`, `AVG(A1:B2)`, `MIN(A1:B2)`, `MAX(A1:B2)`. Formulas begin
with `=`; literal empty cells are zero in formulas. Text references return
`#VALUE!`; division by zero, cycles, invalid references and resource limits
are visible error cells. Evaluation caches results and is capped at 100,000
steps and depth 48. This is a small formula language, not Excel compatibility.
`AVERAGE` aliases `AVG`. `COUNT` counts numeric cells including numeric text
and formulas. `COUNTA` counts nonempty cells. Both propagate formula errors.
Unlike COUNT, AVG counts empty references as zero. MIN and MAX compare values
without adding them, so an overflowing sum does not invalidate their results.
CSV fields are quoted; suspicious formula-like raw text gets a leading
apostrophe to reduce spreadsheet injection. The JSON retains original values.
HTML escapes content, contains a restrictive CSP and no scripts or network
resources. It is a static export, not a graphical live editor.

The service stores up to 2,000 items and 256 KiB serialized content per item,
subject to the workspace database quota. Markdown editing, DOCX/XLSX/PPTX
import/export, charts, rich styling, collaboration and full office file compatibility remain future work.

## Local mailbox

```sh
cargo run --release -- workspace data/personal.sqlite mail --help
cargo run --release -- workspace data/personal.sqlite mail put examples/mail-draft.json
cargo run --release -- workspace data/personal.sqlite mail import demo-inbox examples/mail-inbox.eml
cargo run --release -- workspace data/personal.sqlite mail list inbox
cargo run --release -- workspace data/personal.sqlite mail search fictional
cargo run --release -- workspace data/personal.sqlite mail export demo-draft draft.eml
cargo run --release -- workspace data/personal.sqlite mail mark demo-inbox read 1
cargo run --release -- workspace data/personal.sqlite mail move demo-inbox archive 2
```

Mail records have one simple ASCII From and To address, a printable ASCII
subject and a UTF-8 body of up to 64 KiB. Folders: inbox, draft, archive and
trash. Edits, read/unread changes and moves require revision checks.
Permanent deletion is restricted to trash. Mail search uses SQLite FTS5 and
excludes trash; listing metadata avoids loading full message bodies.
`mail put FILE.json [EXPECTED_REVISION]` creates or updates JSON records;
`mail get ID` retrieves the body. Store up to 5,000 messages subject to the
database quota.

Import supports an explicitly limited subset of plain text EML: simple
addresses, ASCII unfolded headers, no duplicate headers, 7bit or 8bit body
and ASCII/UTF-8 text/plain. Unsupported multipart/HTML/attachments, encoded
headers and transfer encodings fail instead of being silently displayed.
Export produces a plain-text EML file with CRLF, Date based on last update
and a local Message-ID. The file is **not sent**. SMTP, IMAP, mail authentication,
DNS, delivery queues, attachment processing, mailbox synchronization, spam
controls and abuse prevention remain future work.

Private tables are created when the workspace is opened; existing v0.8
workspace records and vault objects are retained. `workspace DB check` now
checks mailbox FTS integrity too. Workspace JSONL export still covers the
original notes/tasks/events/contacts, not office items and mail; use individual
exports or a closed-database backup for complete data.
