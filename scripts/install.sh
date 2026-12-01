#!/usr/bin/env bash
# Build the Rust app and put `sr` and `smart-routing-gui` in ~/.local/bin.
# System service (Linux, needs root): `sudo sr install` afterwards. Needs `ip` (iproute2).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$HOME/.local/bin"
command -v cargo >/dev/null || { echo "Rust is missing: https://rustup.rs" >&2; exit 1; }
cargo build --release --manifest-path "$ROOT/rust/Cargo.toml"
mkdir -p "$BIN"
install -m 755 "$ROOT/rust/target/release/sr" "$ROOT/rust/target/release/smart-routing-gui" "$BIN/"
echo "Installed to $BIN. Next: sudo $BIN/sr install   (starts the routing service)"
