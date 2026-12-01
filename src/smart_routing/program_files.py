"""A root-owned copy of Smart Routing's code, for privileged commands.

Why: `pkexec` starts a program as root. If that program is read from a folder
the user can edit (a venv in the home folder, or a source checkout), anything
running as the user could change the code and gain root the next time the
password prompt is accepted.

So Setup copies the code to `/usr/lib/smart-routing`, owned by root, and adds a
small helper at a fixed path. Privileged commands run through that helper.
A polkit policy names the helper, so the password prompt is clear and one
approval covers several actions.

Distro packages install the code in a root-owned place already. Then nothing
extra is needed (the state is "managed").
"""
from __future__ import annotations

import functools
import hashlib
import os
import shutil
from pathlib import Path

from . import __version__
from .systemd_nm import install_bytes

INSTALL_ROOT = Path("/usr/lib/smart-routing")
HELPER_PATH = Path("/usr/libexec/smart-routing/helper")
POLICY_PATH = Path("/usr/share/polkit-1/actions/org.smartrouting.policy")

# Commands the helper will run as root. `setup` is not here: it installs this
# copy, so it must run from the new code.
HELPER_COMMANDS = ("apply", "shares", "switch", "on", "off", "uninstall", "weights", "service", "ipv6")

HELPER_TEXT = f"""#!/bin/sh
# Smart Routing helper. Runs the installed Smart Routing code as root.
# Only these commands are allowed.
case "${{1:-}}" in
  {"|".join(HELPER_COMMANDS)}) ;;
  *) echo "Smart Routing: that command is not allowed here." >&2; exit 2 ;;
esac
exec /usr/bin/python3 -I -c 'import sys; sys.path.insert(0, "{INSTALL_ROOT}/current"); from smart_routing.cli import main; raise SystemExit(main(sys.argv[1:]))' "$@"
"""

POLICY_TEXT = f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE policyconfig PUBLIC "-//freedesktop//DTD PolicyKit Policy Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/PolicyKit/1.0/policyconfig.dtd">
<policyconfig>
  <vendor>Smart Routing</vendor>
  <action id="org.smartrouting.manage">
    <description>Change how this computer uses its internet connections</description>
    <message>Smart Routing needs your permission to change how your computer uses its internet connections.</message>
    <defaults>
      <allow_any>auth_admin</allow_any>
      <allow_inactive>auth_admin</allow_inactive>
      <allow_active>auth_admin_keep</allow_active>
    </defaults>
    <annotate key="org.freedesktop.policykit.exec.path">{HELPER_PATH}</annotate>
  </action>
</policyconfig>
"""


def package_dir() -> Path:
    """The smart_routing folder this code is running from."""
    return Path(__file__).resolve().parent


def root_owned_chain(path: Path) -> bool:
    """True when `path` and every folder above it belong to root and nobody else can write there."""
    try:
        p = path.resolve()
    except OSError:
        return False
    for d in (p, *p.parents):
        try:
            st = d.stat()
        except OSError:
            return False
        if st.st_uid != 0 or st.st_mode & 0o022:
            return False
    return True


@functools.cache
def tree_is_trusted() -> bool:
    """The running code sits in a root-owned place (a distro package)."""
    return root_owned_chain(package_dir())


@functools.cache  # the running code cannot change under us, and the Home screen asks every 5 seconds
def tree_id() -> str:
    """Version plus a short fingerprint of the code, so changed code is noticed."""
    h = hashlib.sha256()
    root = package_dir()
    for f in sorted(root.rglob("*")):
        if not f.is_file() or "__pycache__" in f.parts or f.suffix == ".pyc":
            continue
        h.update(str(f.relative_to(root)).encode())
        h.update(b"\0")
        h.update(f.read_bytes())
        h.update(b"\0")
    return f"{__version__}-{h.hexdigest()[:12]}"


def installed_id() -> str | None:
    """Id of the copy the helper will run, or None when there is none."""
    link = INSTALL_ROOT / "current"
    try:
        target = os.readlink(link)
    except OSError:
        return None
    if not (INSTALL_ROOT / target / "smart_routing").is_dir():
        return None
    return Path(target).name


def helper_ready() -> bool:
    """The helper and the root-owned copy are in place and safe to use."""
    return (
        HELPER_PATH.is_file()
        and installed_id() is not None
        and root_owned_chain(HELPER_PATH)
        and root_owned_chain(INSTALL_ROOT / "current")
    )


def state() -> str:
    """managed, missing, outdated or current."""
    if tree_is_trusted():
        return "managed"
    cur = installed_id()
    if cur is None or not HELPER_PATH.is_file():
        return "missing"
    return "current" if cur == tree_id() else "outdated"


def lib_for_root() -> str:
    """Folder root should put on the Python path for the `smart-routing` command."""
    if tree_is_trusted():
        return str(package_dir().parent)
    return str(INSTALL_ROOT / "current")


def _install_release(want: str) -> None:
    releases = INSTALL_ROOT / "releases"
    releases.mkdir(parents=True, exist_ok=True)
    os.chmod(INSTALL_ROOT, 0o755)
    tmp = releases / f".tmp-{want}-{os.getpid()}"
    shutil.rmtree(tmp, ignore_errors=True)
    shutil.copytree(
        package_dir(), tmp / "smart_routing",
        ignore=shutil.ignore_patterns("__pycache__", "*.pyc"),
    )
    for dirpath, dirs, files in os.walk(tmp):
        os.chmod(dirpath, 0o755)
        for name in files:
            os.chmod(os.path.join(dirpath, name), 0o644)
    final = releases / want
    if final.exists():
        shutil.rmtree(final)
    os.rename(tmp, final)

    previous = installed_id()
    link_tmp = INSTALL_ROOT / f".current-{os.getpid()}"
    if link_tmp.is_symlink() or link_tmp.exists():
        link_tmp.unlink()
    os.symlink(f"releases/{want}", link_tmp)
    os.replace(link_tmp, INSTALL_ROOT / "current")  # one atomic step

    # Keep the new copy and the one before it. Remove the rest.
    for old in releases.iterdir():
        if old.name.startswith(".tmp-") or old.name not in {want, previous}:
            shutil.rmtree(old, ignore_errors=True)


def install(dry_run: bool = False) -> list[dict]:
    """Install or refresh the root-owned copy, the helper and the policy."""
    if tree_is_trusted():
        return [{"name": "program_files", "status": "skipped",
                 "path": str(package_dir()), "detail": "Installed by your system's package manager."}]
    want = tree_id()
    results = []
    if installed_id() == want:
        results.append({"name": "program_files", "status": "unchanged", "path": str(INSTALL_ROOT)})
    elif dry_run:
        results.append({"name": "program_files", "status": "would-install", "path": str(INSTALL_ROOT)})
    else:
        _install_release(want)
        results.append({"name": "program_files", "status": "installed", "path": str(INSTALL_ROOT)})
    results.append(install_bytes(HELPER_PATH, HELPER_TEXT.encode(), 0o755, "helper", dry_run))
    results.append(install_bytes(POLICY_PATH, POLICY_TEXT.encode(), 0o644, "polkit_policy", dry_run))
    return results
