#!/usr/bin/env bash
# Build Smart Routing and install it, or update an installed copy.
#
# Linux: installs system-wide with `sudo sr install` (programs in /usr/local/bin, the background
# service, the menu entry and logo), restarts the service, checks that it runs, and reopens any
# window that was open so it runs the new version. Older copies in ~/.local/bin and the menu
# entries they wrote are removed. Your settings are kept.
# Other systems: copies the programs to ~/.local/bin (there is no service there).
#
#   ./scripts/install.sh            build and install
#   ./scripts/install.sh --force    install even though a .deb/.rpm/Arch package is installed
#
# Needs Rust (https://rustup.rs) and, on Linux, `ip` (iproute2).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=common.sh
. "$ROOT/scripts/common.sh"

FORCE=0
for arg in "$@"; do
    case "$arg" in
        --force) FORCE=1 ;;
        -h | --help)
            sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) die "unknown option $arg (see --help)" ;;
    esac
done

command -v cargo >/dev/null || die "Rust is missing: install it from https://rustup.rs"

if [[ "$(uname -s)" != Linux ]]; then
    cargo build --release --manifest-path "$ROOT/rust/Cargo.toml"
    mkdir -p "$USER_BIN"
    install -m 755 "$ROOT/rust/target/release/sr" "$ROOT/rust/target/release/smart-routing-gui" "$USER_BIN/"
    say "Installed to $USER_BIN. Run smart-routing-gui, then start the local proxy on the Proxy page."
    exit 0
fi

# Two copies would each have a service unit, and the one in /etc would hide the package's.
pkg="$(packaged_by)"
if [[ -n "$pkg" && "$FORCE" == 0 ]]; then
    die "Smart Routing is already installed from a package. Update it with a newer package, or
remove it first with: $(package_remove_hint "$pkg")
(./scripts/install.sh --force installs anyway, in /usr/local/bin.)"
fi

# Fail before a long build rather than after it. `sr install` names the package command.
command -v ip >/dev/null || warn "\`ip\` (iproute2) is missing; the installer will say how to add it."

cargo build --release --manifest-path "$ROOT/rust/Cargo.toml"
OUT="$ROOT/rust/target/release"

say "Installing system-wide; this asks for your password."
sudo -v
# Close open windows first: an old one keeps running old code and holds the local proxy's port,
# so the new service could not start its proxy.
closed="$(close_windows)"
sudo "$OUT/sr" install
remove_user_copies
remove_stale_menu_entries
refresh_system_menu

# The service restarts during `sr install`; give it a moment to come up before checking.
for _ in 1 2 3 4 5 6 7 8 9 10; do
    service_running && break
    sleep 0.5
done
if service_running; then
    say "The background service is running."
elif [[ -d /run/systemd/system ]]; then
    warn "the background service did not start. See why with: journalctl -u $SERVICE -n 30"
else
    warn "systemd is not running here; start 'sudo sr daemon' with your init system."
fi

if [[ "$closed" != 0 ]]; then
    if [[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]]; then
        setsid -f /usr/local/bin/smart-routing-gui >/dev/null 2>&1 </dev/null || true
        say "Reopened the Smart Routing window with the new version."
    else
        say "Closed the open Smart Routing window; open it again from your menu."
    fi
fi
say "Done. Open Smart Routing from your menu, or run smart-routing-gui."
