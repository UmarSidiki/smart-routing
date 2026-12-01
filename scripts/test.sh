#!/usr/bin/env bash
# Run the tests, offscreen. Uses the project's .venv if there is one, else the system Python.
#
#   ./scripts/test.sh            everything
#   ./scripts/test.sh -k health  extra arguments go to pytest
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export PYTHONPATH="$ROOT/src${PYTHONPATH:+:$PYTHONPATH}"
export QT_QPA_PLATFORM="${QT_QPA_PLATFORM:-offscreen}"

for python in "$ROOT/.venv/bin/python" python3; do
    if command -v "$python" >/dev/null 2>&1 && "$python" -m pytest --version >/dev/null 2>&1; then
        exec "$python" -m pytest "$@"
    fi
done
echo "pytest was not found. Make an environment:" >&2
echo "  python3 -m venv --system-site-packages .venv && .venv/bin/pip install -e '.[gui,dev]'" >&2
exit 1
