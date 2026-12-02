#!/usr/bin/env bash
# Remove Smart Routing.
#
# Linux: closes open windows, stops the background service (which puts your routes back), and
# removes the programs, the service, the menu entry and the logo (`sudo sr uninstall`), plus any
# older copies in ~/.local/bin and the menu entries they wrote. Settings are kept unless --purge.
# A copy installed from a .deb/.rpm/Arch package is removed with the package manager; this
# script says how.
#
#   ./scripts/uninstall.sh            remove the program, keep settings
#   ./scripts/uninstall.sh --purge    also delete settings and data usage
#                                     (/etc/smart-routing, /var/lib/smart-routing,
#                                      ~/.config/smart-routing)
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=common.sh
. "$ROOT/scripts/common.sh"

PURGE=0
for arg in "$@"; do
    case "$arg" in
        --purge) PURGE=1 ;;
        -h | --help)
            sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) die "unknown option $arg (see --help)" ;;
    esac
done

closed="$(close_windows)"
[[ "$closed" != 0 ]] && say "Closed the open Smart Routing window."

if [[ "$(uname -s)" == Linux ]]; then
    if [[ -x /usr/local/bin/sr ]]; then
        say "Removing the system-wide install; this asks for your password."
        # Stops and disables the service first; stopping it removes our routes.
        sudo /usr/local/bin/sr uninstall
        refresh_system_menu
    elif [[ -f "/etc/systemd/system/$SERVICE" ]]; then
        # The program is gone but its service was left behind.
        say "Removing a leftover background service; this asks for your password."
        sudo systemctl disable --now "$SERVICE" || true
        sudo rm -f "/etc/systemd/system/$SERVICE"
        sudo systemctl daemon-reload || true
    fi
    pkg="$(packaged_by)"
    if [[ -n "$pkg" ]]; then
        say "Smart Routing is also installed from a package. Remove it with:"
        say "  $(package_remove_hint "$pkg")"
    fi
fi

remove_user_copies
remove_stale_menu_entries

if [[ "$PURGE" == 1 ]]; then
    if [[ "$(uname -s)" == Linux && -n "$(packaged_by)" ]]; then
        warn "settings in /etc/smart-routing are kept while the package is installed."
    elif [[ -d /etc/smart-routing || -d /var/lib/smart-routing ]]; then
        sudo rm -rf /etc/smart-routing /var/lib/smart-routing
        say "Deleted /etc/smart-routing and /var/lib/smart-routing."
    fi
    user_conf="${XDG_CONFIG_HOME:-$HOME/.config}/smart-routing"
    if [[ -d "$user_conf" ]]; then
        rm -rf "$user_conf"
        say "Deleted $user_conf."
    fi
else
    say "Settings are kept (/etc/smart-routing, ~/.config/smart-routing). Delete them with --purge."
fi
say "Done."
