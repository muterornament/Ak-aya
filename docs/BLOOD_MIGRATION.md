# Blood migration track

Status: experimental migration spike. This branch does **not** replace the Rust implementation yet.

## Why Blood

Akṣaya is evaluating [Blood](https://github.com/anomalyco/blood), a native-compiling, ownership-checked language with no garbage collector, structured concurrency, incremental checks and native/WebAssembly targets.

Blood is currently pre-alpha. Its ownership checker has known gaps, APIs can change before 1.0, and its cryptography/TLS are unaudited. Therefore this branch must not be used for public production services, security boundaries, credential handling or untrusted network-facing TLS.

## Migration rule

Keep the existing Rust implementation as the known-good fallback until a Blood replacement passes the same correctness, compatibility, security and resource tests. Do not delete or bulk-convert Rust modules.

## Proposed stages

1. **Toolchain pin and smoke test** — pin an exact Blood release in a small isolated package; record compiler, OS, CPU and build requirements. CI must report unsupported hosts as skipped, not passed.
2. **Pure algorithms** — port deterministic, allocation-bounded components first: token normalization, query parsing, snippet selection and ranking score calculation. Preserve reference fixtures and compare byte-for-byte or within explicit numeric tolerances.
3. **Storage adapters** — prototype a read-only SQLite/FTS adapter. Do not migrate the live database format until crash recovery, schema migration and integrity tests pass.
4. **Crawler primitives** — only after HTTP dependency and cancellation semantics are proven. Keep fetch concurrency, response bytes, redirects, per-host rate and total memory explicitly bounded.
5. **Service/API** — only after HTTP behavior, request limits, graceful shutdown and security review are complete. Do not use Blood's unaudited TLS/crypto; terminate TLS at a reviewed reverse proxy meanwhile.
6. **Performance gate** — compare optimized release builds against the current Rust baseline on identical hardware and corpora. Measure peak RSS, CPU time, p50/p95 latency, throughput, binary size, cold start and energy where available.
7. **Promotion** — replace a Rust component only when correctness is equivalent, memory/latency targets improve or remain acceptable, and supported-platform CI is green.

## Required gates

- Exact Blood compiler version and lockfile committed.
- Linux x86-64 and ARM64 tested; Windows and macOS only when the upstream compiler supports the required target. Blood's Windows support is experimental.
- Unit, property, fuzz, malformed-input, cancellation and concurrency tests.
- No claims of memory safety based solely on the language; isolate network-facing components and review generated/native boundaries.
- No production cryptography or TLS from Blood until independently audited.
- Benchmark methodology, raw results and hardware details published.

## Current architecture

The existing search engine remains Rust-led, with its existing C/C++ kernels. This branch is a parallel evaluation track. It does not claim that any Rust code has already been ported or that Blood is faster on Akṣaya workloads.

## Upstream references

- https://github.com/anomalyco/blood
- https://github.com/anomalyco/blood/blob/dev/README.md
- https://github.com/anomalyco/blood/blob/dev/AGENTS.md
