#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export PYTHONPATH="$ROOT/src${PYTHONPATH:+:$PYTHONPATH}"
export QT_QPA_PLATFORM="${QT_QPA_PLATFORM:-offscreen}"

if command -v pytest >/dev/null 2>&1; then
    exec pytest "$@"
elif python3 -m pytest --version >/dev/null 2>&1; then
    exec python3 -m pytest "$@"
elif [[ -x "$HOME/.local/share/smart-routing/venv/bin/pytest" ]]; then
    exec "$HOME/.local/share/smart-routing/venv/bin/pytest" "$@"
else
    FALLBACK=$(find /tmp -name pytest -path "*/bin/pytest" 2>/dev/null | head -n1 || true)
    if [[ -n "$FALLBACK" && -x "$FALLBACK" ]]; then
        exec "$FALLBACK" "$@"
    fi
    echo "pytest not found. Install it with: sudo pacman -S python-pytest (Arch) or pip install pytest" >&2
    exit 1
fi
