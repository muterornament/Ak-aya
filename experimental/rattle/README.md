# Akṣaya Rattle policy experiment

**Status: original Rattle source integrated; portable runtime tested; formal verification has not been run.**

Akṣaya uses Anthropic's [Rattle](https://github.com/anthropics/rattle), a Rust-like research language with AnTT contracts, as an experimental language for small deterministic policies. The original Akṣaya code lives here and is MIT-licensed. The separate upstream toolchain is Apache-2.0; it is not vendored in this repository.

## Actual integration

The search engine imports four policies from [policy/src/lib.rt](policy/src/lib.rt):

| Rattle function | Used in the engine | Intended postcondition |
| --- | --- | --- |
| `result_limit` | Web/API results, index and media result limits | Clamp any unsigned request to 1..50 |
| `candidate_window` | BM25 candidate retrieval before reranking | Exactly five times the clamped result limit, never more than 250 |
| `frontier_capacity` | Crawler's discovery frontier | Four URLs per requested page up to 20,000, without multiplication overflow |
| `crawl_retry_seconds` | Persistent scheduler retry delay | Saturating exponential delay in 60..61,440 seconds |

AnTT's [specification](policy/specs/Lib.antt) defines the result clamp mathematically. The [proof entry point](policy/proofs/Lib.antt) invokes the upstream default proof tactic; all unsolved obligations must fail the Rattle proof build. There are no assumed axioms or intentionally disabled proof checks in our Bazel rules.

```text
policy/src/lib.rt + specs/Lib.antt + proofs/Lib.antt
           |
           +-- normal Cargo build: restricted source-body projection
           |      -> rustc -> portable Akṣaya Search (tested)
           |
           +-- optional Rattle Bazel build
                  -> contracts + proof obligations -> native x86-64 Linux smoke binary
                  (not yet executed; no proof claim)
```

### Portable runtime

Normal users continue to build and run Akṣaya through Cargo on Linux, Windows and macOS. [build.rs](../../build.rs) mechanically removes only one-line `ensures` postconditions and the `#[total]` marker from the deliberately small Rust-compatible source. It rejects `requires` and unsupported signature forms, then rustc type-checks and compiles those same function bodies. No separate handwritten implementation, build-time network request, Rattle compiler, subprocess or proof runtime is required for these policies. This projection is **not** a Rattle compiler and does **not** establish that the contracts are true.

The Rust test suite checks the original three policy functions against mathematical reference calculations across 100,001 consecutive input values and the two largest u64 values, plus bounded retry policy test cases and end-to-end crawler, query and catalog tests.

```sh
cargo test --locked
cargo run --release -- serve
```

## Run the actual Rattle proof check

Rattle's official [setup instructions](https://github.com/anthropics/rattle/tree/main/rattle) describe a source bootstrap taking about four to six hours on 12 CPU cores and 32 GiB RAM. It currently targets x86-64 Linux with AVX2; the project is an unmaintained and unaudited research preview. Its toolchain must not be trusted for untrusted-code execution or production security verification.

The experiment is written against the pinned upstream commit in [UPSTREAM_REVISION](UPSTREAM_REVISION). Set aside time, disk space and an isolated Linux development environment. A normal Akṣaya build does not require this.

From Akṣaya's repository root, in a shell with Rust, gcc and Bazelisk installed as `bazel` (or `bazelisk` for our helper):

```sh
git clone https://github.com/anthropics/rattle.git ../rattle-upstream
git -C ../rattle-upstream checkout "$(cat experimental/rattle/UPSTREAM_REVISION)"
(cd ../rattle-upstream/antt && rustup target add x86_64-unknown-linux-musl)
(cd ../rattle-upstream/rattle && ./bootstrap.sh)
./scripts/verify-rattle.sh ../rattle-upstream
```

The helper requires a locally bootstrapped compiler and checks the pinned Git revision. It creates a temporary external Bazel module, builds the Rattle library and smoke executable with `proved = True`, and compares the executable's output with expected values. Bazel may fetch its normal build dependencies. The helper never changes a tracked upstream file, and never calls `--unproved`. The helper ignores user Bazel rc files to avoid accidentally selecting code-only output or disabling proof checks. A nonzero command or mismatched smoke output is a failure. Rattle syntax and proof obligations remain **unvalidated** until this succeeds on the pinned toolchain; the default tactic may need additional original proofs.

The smoke executable is intentionally offline, takes no input, and is not used in the HTTP request path. Current standard CI tests the portable Rust runtime only. Do not treat a Rust test pass as an AnTT proof or claim that Akṣaya as a whole has been formally verified.

## Further Rattle workstreams

- Bounded query parsing with explicit token limits.
- Posting-list intersection, delta encoding and ranking arithmetic.
- Cache capacity and eviction invariants.
- Resource scheduling and queue invariants.
- Small standalone proof-checked processing tools once the toolchain is validated.

Use the experimental branch and keep the portable runtime independent of the upstream compiler. Do not add heavy proof checking to every platform build or run Rattle on crawled input until its trust and deployment limitations are reviewed.
