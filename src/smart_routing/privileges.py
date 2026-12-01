from __future__ import annotations

import os
import shutil
import subprocess
import sys
from pathlib import Path

from . import program_files

# Developers running from a source folder can allow it. Normal users never need this.
ALLOW_TREE_ENV = "SMART_ROUTING_ALLOW_TREE"


class SetupNeeded(RuntimeError):
    """Raised when no safe way to run a command as root exists yet."""


SETUP_NEEDED_MESSAGE = (
    "Smart Routing needs to install its system files first. "
    "Open Check and repair, then choose Set up."
)


def package_root() -> str:
    """Folder that contains the smart_routing package."""
    return str(Path(__file__).resolve().parent.parent)


def command_after_cli(argv: list[str]) -> list[str] | None:
    """The part of argv after `smart_routing.cli`, or None when argv is not ours."""
    if "smart_routing.cli" not in argv:
        return None
    return argv[argv.index("smart_routing.cli") + 1:]


def subcommand(rest: list[str]) -> str:
    """The command name. Skips global options such as --config PATH."""
    i = 0
    while i < len(rest) and rest[i] in ("--config", "--weights"):
        i += 2
    return rest[i] if i < len(rest) else ""


def with_package_path(argv: list[str]) -> list[str]:
    """Build the command that runs one of our CLI commands as root.

    Safest first:
    1. The helper Setup installed. It runs a root-owned copy of the code.
    2. A root-owned install (a distro package). Run it in place.
    3. `setup` itself, which installs the helper. It has to run from the code
       the user just installed.
    Anything else would run code from a folder the user can edit, as root.
    Refuse, and say what to do. Developers can opt in with
    SMART_ROUTING_ALLOW_TREE=1, which always runs the source folder.
    """
    rest = command_after_cli(argv)
    if rest is None:
        return argv
    cmd = subcommand(rest)
    from_tree = ["env", f"PYTHONPATH={package_root()}"] + argv
    if os.environ.get(ALLOW_TREE_ENV) == "1":
        return from_tree  # a developer testing their own edits
    if cmd in program_files.HELPER_COMMANDS and program_files.helper_ready():
        return [str(program_files.HELPER_PATH)] + rest
    if program_files.tree_is_trusted() or cmd == "setup":
        return from_tree
    raise SetupNeeded(SETUP_NEEDED_MESSAGE)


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
    try:
        cmd += with_package_path(argv)
    except SetupNeeded as e:
        print(f"ERROR: {e}", file=sys.stderr)
        return 1
    return subprocess.call(cmd)
