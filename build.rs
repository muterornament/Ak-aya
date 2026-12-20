// Compile the common Rust-compatible function bodies from the .rt source.
// This small restricted projection is NOT a Rattle compiler or proof checker.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=native/rank.c");
    println!("cargo:rerun-if-changed=native/fingerprint.cpp");
    cc::Build::new()
        .file("native/rank.c")
        .opt_level(2)
        .warnings(true)
        .compile("ak_rank");
    cc::Build::new()
        .cpp(true)
        .file("native/fingerprint.cpp")
        .std("c++14")
        .opt_level(2)
        .warnings(true)
        .compile("ak_fingerprint");

    const SOURCE: &str = "experimental/rattle/policy/src/lib.rt";
    println!("cargo:rerun-if-changed={SOURCE}");
    println!("cargo:rerun-if-changed=build.rs");
    let source = fs::read_to_string(SOURCE).expect("read original Rattle policy source");
    let mut portable = String::from(
        "// Generated from the Rattle policy; formal contracts are not checked by rustc.\n",
    );
    enum State {
        Body,
        Signature,
        Contracts(usize),
    }
    let mut state = State::Body;
    let mut functions = 0;
    for line in source.lines() {
        let trimmed = line.trim();
        match state {
            State::Body => {
                if trimmed == "#[total]" {
                    state = State::Signature;
                    continue;
                }
                assert!(
                    !trimmed.starts_with("requires")
                        && !trimmed.starts_with("ensures")
                        && !trimmed.starts_with("ghost")
                        && !trimmed.starts_with("pub fn"),
                    "unsupported annotation or uncontracted function in portable policy: {line}"
                );
                portable.push_str(line);
                portable.push('\n');
            }
            State::Signature => {
                assert!(
                    trimmed.starts_with("pub fn ") && trimmed.ends_with("-> u64"),
                    "expected a one-line total policy signature: {line}"
                );
                portable.push_str(line);
                portable.push('\n');
                state = State::Contracts(0);
            }
            State::Contracts(count) => {
                // Only single-line postconditions may be projected away.
                // A requires/precondition or other proof-specific syntax is
                // intentionally rejected, rather than silently discarded.
                if let Some(clause) = trimmed.strip_prefix("ensures { ") {
                    let formula = clause
                        .strip_suffix(" }")
                        .expect("postconditions must occupy a single line");
                    assert!(
                        !formula.is_empty() && !formula.contains(['{', '}']),
                        "unsupported postcondition structure"
                    );
                    state = State::Contracts(count + 1);
                } else {
                    assert!(
                        trimmed == "{" && count > 0,
                        "unsupported policy signature or missing postcondition: {line}"
                    );
                    portable.push_str(line);
                    portable.push('\n');
                    functions += 1;
                    state = State::Body;
                }
            }
        }
    }
    assert!(
        matches!(state, State::Body) && functions > 0,
        "incomplete Rattle policy"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    fs::write(out.join("search_policy.rs"), portable).expect("write portable policy");
}
