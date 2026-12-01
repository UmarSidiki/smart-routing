#!/usr/bin/env bash
# Developer run: build and open the Rust GUI. Extra arguments go to the GUI.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec cargo run --manifest-path "$ROOT/rust/Cargo.toml" -p sr-gui --bin smart-routing-gui -- "$@"
