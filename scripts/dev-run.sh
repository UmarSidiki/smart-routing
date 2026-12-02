#!/usr/bin/env bash
# Developer run: build and open the window from this checkout.
#
#   ./scripts/dev-run.sh                  open the window (debug build)
#   ./scripts/dev-run.sh --release        optimised build, as installed
#   ./scripts/dev-run.sh --demo           made-up connections; changes nothing, uses no network
#   ./scripts/dev-run.sh --page proxy     open one page (home, apps, proxy, speed-test, health,
#                                         activity, settings)
#
# Other arguments go to the window. With the background service running, the window shows and
# changes the service's state; the service is the installed version, not this checkout.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=common.sh
. "$ROOT/scripts/common.sh"

profile=()
args=()
demo=0
for arg in "$@"; do
    case "$arg" in
        --release) profile=(--release) ;;
        --demo)
            demo=1
            args+=("$arg")
            ;;
        -h | --help)
            sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) args+=("$arg") ;;
    esac
done

if [[ "$demo" == 0 && "$(uname -s)" == Linux ]]; then
    if service_running; then
        say "The window will use the running background service."
        # The window from this checkout talks to the installed service. If the service's code
        # changed since it was installed, new things (such as phone proxy states) will not show.
        sr="$(installed_sr)"
        if [[ -n "$sr" ]] && [[ -n "$(find "$ROOT/rust/crates" -path '*/sr-gui' -prune -o \
            -name '*.rs' -newer "$sr" -print -quit)" ]]; then
            warn "the installed service is older than this checkout. Run ./scripts/install.sh to update it."
        fi
    else
        say "The background service is not running: the window runs on its own with"
        say "~/.config/smart-routing/config.toml and switches to the service once it starts."
    fi
    if [[ -n "$(open_windows)" ]]; then
        warn "another Smart Routing window is open; close it if the local proxy port is taken."
    fi
fi

exec cargo run "${profile[@]}" --manifest-path "$ROOT/rust/Cargo.toml" -p sr-gui \
    --bin smart-routing-gui -- "${args[@]}"
