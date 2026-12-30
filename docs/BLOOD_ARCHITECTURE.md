# Blood-native migration architecture

Status: phase 0 scaffold; not a production replacement yet.

The long-term target is an all-Blood application stack. This branch deliberately preserves the current Rust release branch while the Blood implementation is developed and measured independently. Do not delete the working Rust implementation until the promotion gates pass.

## Target architecture

Akshaya / Antariksa
- Blood application and service layer
- Core: limits, configuration, errors and service contracts
- Search: query parsing, ranking, index orchestration
- Crawler: URL frontier, robots policy and bounded fetch pipeline
- Storage: SQLite/data formats and migration tools
- Workspace: notes, reader, office, mail and vault
- Platform: service catalogue and local gateway
- V8-Blood: isolated JavaScript worker initially; no public embedder API

## First Blood package

blood/akshaya-core is dependency-free and contains deterministic resource-limit primitives. It is the first vertical slice, not a port of the crawler or search engine.

Run from that directory with a compatible Blood toolchain: blood check, blood test, blood lint.

Pin the compiler in the package/workspace once the exact CI-supported release is selected. Blood is pre-alpha and its compiler/API can change before 1.0.

## Migration order

1. Core contracts: resource limits, validated configuration, stable error vocabulary and test fixtures.
2. Pure data logic: query parser, URL canonicalization, Unicode normalization and snippet extraction.
3. Search internals: ranking functions, duplicate fingerprints, index adapters and deterministic evaluation.
4. Workspace: document models, reader extraction, CSV/HTML serializers and migration-safe storage adapters.
5. Crawler/networking: only after the Blood HTTP/TLS stack and platform behavior are reviewed; do not use unaudited Blood TLS for public traffic.
6. Browser engine: port parsing/layout leaf modules behind stable interfaces; retain the current renderer as fallback until parity and fuzzing pass.
7. JavaScript: evaluate V8-Blood as a separate process first. It has no public V8 C++ embedder API, so it is not currently a drop-in in-process browser runtime.
8. Desktop UI: evaluate Blood native UI facilities separately from the Slint baseline; keep the existing UI until platform parity, accessibility and packaging are demonstrated.

## V8-Blood integration contract

- Pin an exact V8-Blood commit and its required Blood/compiler/LLVM versions.
- Start with a separate d8 worker process using a bounded JSON-lines protocol.
- Do not expose filesystem, network, process, cookies or workspace capabilities to page code.
- Enforce wall-clock timeout, memory/process limits, output limits, cancellation and worker restart.
- Keep the worker disabled by default until OS process isolation and adversarial tests pass.
- Do not describe V8-Blood as full upstream V8: its own status lists missing Intl, WebAssembly, debugger, snapshots, public API and non-x64 code generation.

## Compatibility gates

Every ported module needs golden tests against the current implementation; property/fuzz tests for malformed input and boundary values; explicit byte, depth, item and concurrency budgets; data-format and database migration tests; Linux, Windows and macOS build evidence for each claimed target; benchmark comparisons for startup, throughput, p50/p95 latency, peak RSS and binary size; and a documented fallback and rollback procedure.

## Promotion policy

A Blood module becomes the default only after behavior parity, security review, platform packaging and repeatable benchmark improvement. The Rust implementation remains the stable fallback until the entire dependent vertical slice passes. Written in Blood is not itself evidence of faster or safer behavior: measure the actual workload.
