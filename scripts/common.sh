# Shared by install.sh, uninstall.sh and dev-run.sh. Source it; it defines functions only.

SERVICE=smart-routing.service
USER_BIN="$HOME/.local/bin"
USER_APPS="${XDG_DATA_HOME:-$HOME/.local/share}/applications"

say() { printf '%s\n' "$*"; }
warn() { printf 'Note: %s\n' "$*" >&2; }
die() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}

# The distro package that owns /usr/bin/sr (from a .deb, .rpm or Arch package), or nothing.
packaged_by() {
    [[ -e /usr/bin/sr ]] || return 0
    if command -v dpkg-query >/dev/null && dpkg-query -S /usr/bin/sr >/dev/null 2>&1; then
        echo deb
    elif command -v rpm >/dev/null && rpm -qf /usr/bin/sr >/dev/null 2>&1; then
        echo rpm
    elif command -v pacman >/dev/null && pacman -Qqo /usr/bin/sr >/dev/null 2>&1; then
        echo arch
    fi
}

# The command that removes the package, for messages.
package_remove_hint() {
    case "$1" in
        deb) echo "sudo apt remove smart-routing" ;;
        rpm) echo "sudo dnf remove smart-routing   (or: sudo zypper remove smart-routing)" ;;
        arch) echo "sudo pacman -R smart-routing" ;;
    esac
}

# Process ids of this user's open Smart Routing windows. The kernel's process name is cut to 15
# characters, so match the program's path instead.
open_windows() {
    pgrep -u "$(id -u)" -f '(^|/)smart-routing-gui( |$)' || true
}

# Close open windows (an old one keeps running old code and may hold the local proxy's port).
# Prints how many were closed.
close_windows() {
    local pids left
    pids="$(open_windows)"
    if [[ -z "$pids" ]]; then
        echo 0
        return
    fi
    # shellcheck disable=SC2086
    kill $pids 2>/dev/null || true
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        left="$(open_windows)"
        [[ -z "$left" ]] && break
        sleep 0.3
    done
    # shellcheck disable=SC2086
    if [[ -n "$left" ]]; then kill -9 $left 2>/dev/null || true; fi
    wc -l <<<"$pids" | tr -d ' '
}

# Menu entries an older version wrote under ~/.local/share/applications. They hide the system
# entry and point at ~/.local/bin, which no longer has the program.
remove_stale_menu_entries() {
    local entry
    for entry in "$USER_APPS"/smart-routing*.desktop; do
        if [[ -f "$entry" ]] && grep -q "^Exec=$USER_BIN/" "$entry"; then
            rm -f "$entry"
            say "Removed the older menu entry $entry."
        fi
    done
    command -v update-desktop-database >/dev/null && update-desktop-database "$USER_APPS" 2>/dev/null || true
}

# Copies in ~/.local/bin come first on PATH and would run an outdated version.
remove_user_copies() {
    local old
    for old in "$USER_BIN/sr" "$USER_BIN/smart-routing-gui"; do
        if [[ -e "$old" ]]; then
            rm -f "$old"
            say "Removed the older copy $old."
        fi
    done
}

# Let the desktop menu and icon theme notice an added or removed entry and logo.
refresh_system_menu() {
    if command -v update-desktop-database >/dev/null; then
        sudo update-desktop-database -q /usr/share/applications 2>/dev/null || true
    fi
    if command -v gtk-update-icon-cache >/dev/null && [[ -f /usr/share/icons/hicolor/index.theme ]]; then
        sudo gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor 2>/dev/null || true
    fi
}

service_running() {
    command -v systemctl >/dev/null && systemctl is-active --quiet "$SERVICE"
}

# The installed `sr`, wherever it came from.
installed_sr() {
    local p
    for p in /usr/local/bin/sr /usr/bin/sr; do
        [[ -x "$p" ]] && {
            echo "$p"
            return
        }
    done
}
