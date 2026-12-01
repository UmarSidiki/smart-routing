"""The proxy can be anywhere: a phone, another computer, a server. Words people read must say "proxy",
not "phone proxy" or "mobile proxy". (A phone stays a fine example, and "Phone (USB)" names a device.)"""
import ast
from pathlib import Path

import pytest

SRC = Path(__file__).resolve().parent.parent / "src"
FORBIDDEN = ("phone proxy", "phone tunnel", "phone settings", "mobile proxy", "phone hook", "phone address",
             "phone networks", "phone wi-fi")


def strings(path: Path):
    for node in ast.walk(ast.parse(path.read_text())):
        if isinstance(node, ast.Constant) and isinstance(node.value, str):
            yield node.lineno, node.value


@pytest.mark.parametrize("path", sorted(SRC.rglob("*.py")), ids=lambda p: str(p.relative_to(SRC)))
def test_no_phone_only_wording_in_strings(path):
    bad = [(n, s) for n, s in strings(path) if any(f in s.lower() for f in FORBIDDEN)]
    assert not bad, f"say 'proxy', not 'phone ...': {bad[:3]}"


@pytest.mark.parametrize("path", sorted((SRC / "smart_routing" / "resources").iterdir()), ids=lambda p: p.name)
def test_no_phone_only_wording_in_shipped_files(path):
    # Comments in these files are read by people editing them, so they count too.
    text = path.read_text().lower()
    bad = [f for f in FORBIDDEN if f in text]
    assert not bad, f"{path.name} still says {bad}"
