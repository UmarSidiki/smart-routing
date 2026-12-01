"""One safe way to write a file: write beside it, set permissions, rename into place.

A reader never sees a half-written file, and a crash leaves the old file intact.
"""
from __future__ import annotations

import os
from pathlib import Path


def atomic_write(path: Path, data: str | bytes, mode: int = 0o644) -> None:
    """Replace `path` with `data` in one step, with permissions `mode`."""
    tmp = path.with_name(path.name + ".tmp")
    if isinstance(data, bytes):
        tmp.write_bytes(data)
    else:
        tmp.write_text(data)
    os.chmod(tmp, mode)
    tmp.replace(path)
