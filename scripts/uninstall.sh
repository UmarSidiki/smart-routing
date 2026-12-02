#!/usr/bin/env bash
# Remove the user binaries and the menu entry an older version wrote. The system service:
# `sudo sr uninstall` first (or remove the package, if you installed one).
set -euo pipefail
rm -f "$HOME/.local/bin/sr" "$HOME/.local/bin/smart-routing-gui"
rm -f "${XDG_DATA_HOME:-$HOME/.local/share}/applications/smart-routing.desktop"
echo "Removed. If you installed the service, run: sudo sr uninstall"
