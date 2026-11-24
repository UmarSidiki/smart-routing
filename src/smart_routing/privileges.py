from __future__ import annotations

import os
import shutil
import subprocess
import sys
from pathlib import Path


def package_root() -> str:
    """Folder that contains the smart_routing package."""
    return str(Path(__file__).resolve().parent.parent)


def with_package_path(argv: list[str]) -> list[str]:
    """Let root import smart_routing.

    pkexec starts root with a clean environment, and a per-user install
    (pip install --user) is invisible to root. Pass the package folder in.
    Only commands that run our own module are changed.
    """
    if "smart_routing.cli" in argv:
        return ["env", f"PYTHONPATH={package_root()}"] + argv
    return argv


def is_root() -> bool:
    return os.geteuid() == 0


def pkexec_available() -> bool:
    return shutil.which("pkexec") is not None


def run_privileged(argv: list[str], gui: bool = True) -> int:
    """Re-run the current CLI command as root via pkexec."""
    if is_root():
        return subprocess.call(argv)
    if not pkexec_available():
        print("ERROR: pkexec not found. Run this command as root.", file=sys.stderr)
        return 1
    cmd = ["pkexec", "--disable-internal-agent"] if not gui else ["pkexec"]
    cmd += with_package_path(argv)
    return subprocess.call(cmd)
