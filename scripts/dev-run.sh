#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
# Developer run: privileged buttons run THIS source folder as root, so your edits
# take effect. Normal installs never do this: they run a root-owned copy.
export SMART_ROUTING_ALLOW_TREE=1
PYTHONPATH="$ROOT/src${PYTHONPATH:+:$PYTHONPATH}" python3 -m smart_routing_gui.app "$@"
