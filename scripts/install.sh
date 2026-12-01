#!/usr/bin/env bash
# Install Smart Routing for the current user, then open it. The app's setup
# wizard does the rest (system files, optional phone proxy).
#
#   ./scripts/install.sh            install and open the app
#   ./scripts/install.sh --no-open  install only
#
# Safe to run again. Uses a private Python environment, because Arch does not
# allow `pip install --user` into the system Python.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
VENV="$DATA/smart-routing/venv"
BIN="$HOME/.local/bin"
APPS="$DATA/applications"
OPEN=1
[[ "${1:-}" == "--no-open" ]] && OPEN=0

say() { printf '\033[1m%s\033[0m\n' "$*"; }

# 1. System packages (only the missing ones, so no password if all are there).
NEEDED=(python python-pyqt6 python-setuptools polkit iproute2 networkmanager)
if command -v pacman >/dev/null 2>&1; then
  MISSING=$(pacman -T "${NEEDED[@]}" || true)
  if [[ -n "$MISSING" ]]; then
    say "Installing: $MISSING (asks for your password)"
    # shellcheck disable=SC2086
    sudo pacman -S --needed --noconfirm $MISSING
  else
    say "System packages: all present"
  fi
else
  say "This is not Arch Linux. Make sure these are installed: Python 3.10+, PyQt6, setuptools, polkit, iproute2, NetworkManager."
fi

# 2. The app itself, in its own environment. It can see the system's PyQt6.
if [[ ! -x "$VENV/bin/python" ]]; then
  say "Creating the app environment"
  python3 -m venv --system-site-packages "$VENV"
fi
say "Installing Smart Routing"
"$VENV/bin/python" -m pip install --quiet --disable-pip-version-check --no-build-isolation --no-deps -e "$ROOT"

# 3. Commands and the menu entry.
mkdir -p "$BIN" "$APPS"
for cmd in smart-routing smart-routing-gui; do
  ln -sf "$VENV/bin/$cmd" "$BIN/$cmd"
done
ICONS="$DATA/icons/hicolor/scalable/apps"
mkdir -p "$ICONS"
cp "$ROOT/src/smart_routing/resources/smart-routing.svg" "$ICONS/smart-routing.svg"
cat > "$APPS/smart-routing.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=Smart Routing
GenericName=Combine internet connections
Comment=Use all your internet connections at once
Exec=$BIN/smart-routing-gui
Icon=smart-routing
Terminal=false
Categories=Network;
Keywords=internet;network;multipath;load balancing;tether;
StartupNotify=true
DESK

say "Installed."
case ":$PATH:" in
  *":$BIN:"*) ;;
  *) echo "Note: $BIN is not in your PATH. The menu entry works anyway." ;;
esac

# 4. Open the app. On first launch it opens the setup wizard by itself.
if [[ $OPEN -eq 1 && -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]]; then
  say "Opening Smart Routing. The setup wizard will guide you."
  nohup "$BIN/smart-routing-gui" >/dev/null 2>&1 &
fi
