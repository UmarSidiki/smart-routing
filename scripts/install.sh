#!/usr/bin/env bash
# Build Smart Routing and install it.
#
# Linux: installs system-wide with `sudo sr install` (programs in /usr/local/bin and the
# background service), and removes older copies in ~/.local/bin, which would otherwise be found
# first on PATH and run an outdated version. Other systems: copies the programs to ~/.local/bin.
# Needs Rust (https://rustup.rs) and, on Linux, `ip` (iproute2).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$HOME/.local/bin"
command -v cargo >/dev/null || { echo "Rust is missing: https://rustup.rs" >&2; exit 1; }
cargo build --release --manifest-path "$ROOT/rust/Cargo.toml"
OUT="$ROOT/rust/target/release"
if [[ "$(uname -s)" == Linux ]]; then
    echo "Installing system-wide; this asks for your password."
    sudo "$OUT/sr" install
    for old in "$BIN/sr" "$BIN/smart-routing-gui"; do
        if [[ -e "$old" ]]; then
            rm -f "$old"
            echo "Removed the older copy $old (the new one is in /usr/local/bin)."
        fi
    done
    echo "Done. Open Smart Routing from your menu, or run smart-routing-gui."
else
    mkdir -p "$BIN"
    install -m 755 "$OUT/sr" "$OUT/smart-routing-gui" "$BIN/"
    echo "Installed to $BIN. Run smart-routing-gui, then start the local proxy."
fi
