#!/usr/bin/env bash
# Remove the Smart Routing app for the current user.
#
#   ./scripts/uninstall.sh        remove the app only (your connections keep being combined)
#   ./scripts/uninstall.sh --all  first undo Setup (system files, routes), then remove the app
#
# Your settings in ~/.config/tun2socks are always kept.
set -euo pipefail
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
CLI="$HOME/.local/bin/smart-routing"

if [[ "${1:-}" == "--all" ]]; then
  if [[ -x "$CLI" ]]; then
    echo "Undoing Setup (asks for your password)..."
    "$CLI" uninstall
  else
    echo "The smart-routing command is not installed here, so Setup cannot be undone automatically."
  fi
fi

echo "Removing the app, its commands and the menu entry..."
rm -f "$HOME/.local/bin/smart-routing" "$HOME/.local/bin/smart-routing-gui" "$DATA/applications/smart-routing.desktop"
rm -rf "$DATA/smart-routing/venv"
echo "Done. Your settings in ~/.config/tun2socks were kept."
[[ "${1:-}" == "--all" ]] || echo "Setup's system files are still in place. To remove them too, use Remove Smart Routing in the app (Advanced settings, Check and repair) before uninstalling, or run this script with --all."
