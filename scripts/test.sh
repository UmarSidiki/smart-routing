#!/usr/bin/env bash
# Run the Rust checks: format, clippy, tests. Extra arguments go to `cargo test`.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT/rust"
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test "$@"
