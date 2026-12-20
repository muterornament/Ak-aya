#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Run the upstream Rattle proof checker and smoke binary using a locally built,
# explicitly pinned toolchain. Does not clone or bootstrap the compiler.
set -euo pipefail

project="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ $# -ne 1 ]]; then
    echo "Usage: $0 /path/to/anthropics-rattle-checkout" >&2
    exit 2
fi
upstream="$(cd "$1" && pwd)"
expected="$(cat "$project/experimental/rattle/UPSTREAM_REVISION")"
actual="$(git -C "$upstream" rev-parse HEAD)"
if [[ "$actual" != "$expected" ]]; then
    echo "Rattle revision mismatch: expected $expected, found $actual" >&2
    exit 2
fi
if [[ -n "$(git -C "$upstream" status --porcelain --untracked-files=no)" ]]; then
    echo "Refusing a modified tracked toolchain checkout" >&2
    exit 2
fi
if [[ "$(uname -s)" != Linux || "$(uname -m)" != x86_64 ]]; then
    echo "Upstream Rattle currently requires x86-64 Linux" >&2
    exit 2
fi
if [[ ! -x "$upstream/rattle/build/rattle" ]]; then
    echo "Build Rattle with its upstream bootstrap.sh first; see experimental/rattle/README.md" >&2
    exit 2
fi
if command -v bazelisk >/dev/null; then
    bazel_cmd=bazelisk
elif command -v bazel >/dev/null; then
    bazel_cmd=bazel
else
    echo "Install Bazelisk as bazel or bazelisk" >&2
    exit 2
fi
workspace="$(mktemp -d)"
trap 'rm -rf "$workspace"' EXIT
cp -R "$project/experimental/rattle/policy/." "$workspace/"
cp "$upstream/rattle/.bazelversion" "$workspace/.bazelversion"
# Use a temporary external Bazel module. The upstream checkout is not modified.
# Quote the local override path for a Starlark string literal.
escaped="${upstream//\\/\\\\}"
escaped="${escaped//\"/\\\"}"
if [[ "$escaped" == *$'\n'* || "$escaped" == *$'\r'* ]]; then
    echo "Toolchain path must not contain newlines" >&2
    exit 2
fi
cat > "$workspace/MODULE.bazel" <<MODULE
module(name = "akshaya_policy_verification")
bazel_dep(name = "rattle")
local_path_override(module_name = "rattle", path = "$escaped/rattle")
MODULE
cd "$workspace"
# Ignore local/user rc flags that could silently select only code outputs.
"$bazel_cmd" --ignore_all_rc_files build //:search_policy //smoke:policy_smoke
actual_output="$("$bazel_cmd" --ignore_all_rc_files run //smoke:policy_smoke)"
expected_output=$'1 250 20000\n50 10 40'
if [[ "$actual_output" != "$expected_output" ]]; then
    printf 'Rattle smoke output did not match:\n%s\n' "$actual_output" >&2
    exit 1
fi
echo "Rattle proof build and smoke output checks passed."
