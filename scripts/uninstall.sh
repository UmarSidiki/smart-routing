#!/usr/bin/env bash
# Remove the user binaries. The system service: `sudo sr uninstall` first.
set -euo pipefail
rm -f "$HOME/.local/bin/sr" "$HOME/.local/bin/smart-routing-gui"
echo "Removed. If you installed the service, run: sudo sr uninstall"
