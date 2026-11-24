from __future__ import annotations

import os
import shutil
from pathlib import Path
from datetime import datetime

RESOURCE_DIR = Path(__file__).resolve().parent / "resources"

ASSETS = {
    "smart_multipath": {
        "src": RESOURCE_DIR / "smart-multipath.sh",
        "dst": Path("/usr/local/bin/smart-multipath.sh"),
        "mode": 0o755,
    },
    "dispatcher_90": {
        "src": RESOURCE_DIR / "90-smart-multipath.dispatcher",
        "dst": Path("/etc/NetworkManager/dispatcher.d/90-smart-multipath"),
        "mode": 0o755,
    },
    "sysctl": {
        "src": RESOURCE_DIR / "99-multipath.conf",
        "dst": Path("/etc/sysctl.d/99-multipath.conf"),
        "mode": 0o644,
    },
    "tun2socks_service": {
        "src": RESOURCE_DIR / "tun2socks.service",
        "dst": Path("/etc/systemd/system/tun2socks.service"),
        "mode": 0o644,
    },
}


def render_asset(src: Path) -> bytes:
    """Read an asset and fill in the real user's home folder."""
    from .config import user_home

    return src.read_bytes().replace(b"@USER_HOME@", str(user_home()).encode())


def backup_file(path: Path) -> str | None:
    if not path.exists():
        return None
    ts = datetime.now().strftime("%Y%m%d-%H%M%S")
    backup = path.with_name(path.name + f".bak.smart-routing.{ts}")
    shutil.copy2(path, backup)
    return str(backup)


def install_asset(name: str, dry_run: bool = False) -> dict:
    spec = ASSETS[name]
    src: Path = spec["src"]
    dst: Path = spec["dst"]
    mode: int = spec["mode"]
    content = render_asset(src)
    if dst.exists():
        existing = dst.read_bytes()
        if existing == content and (dst.stat().st_mode & 0o777) == mode:
            return {"name": name, "status": "unchanged", "path": str(dst)}
    if dry_run:
        return {"name": name, "status": "would-install", "path": str(dst)}
    dst.parent.mkdir(parents=True, exist_ok=True)
    backup = backup_file(dst)
    tmp = dst.with_suffix(dst.suffix + ".tmp")
    tmp.write_bytes(content)
    os.chmod(tmp, mode)
    tmp.replace(dst)
    os.chmod(dst, mode)
    return {"name": name, "status": "installed", "path": str(dst), "backup": backup}


def patch_99_tun2socks(dry_run: bool = False) -> dict:
    dst = Path("/etc/NetworkManager/dispatcher.d/99-tun2socks")
    resource = RESOURCE_DIR / "99-tun2socks.dispatcher"
    if not dst.exists():
        if dry_run:
            return {"name": "dispatcher_99", "status": "would-install", "path": str(dst)}
        dst.parent.mkdir(parents=True, exist_ok=True)
        backup = None
        content = resource.read_bytes()
        tmp = dst.with_suffix(".tmp")
        tmp.write_bytes(content)
        os.chmod(tmp, 0o755)
        tmp.replace(dst)
        return {"name": "dispatcher_99", "status": "installed", "path": str(dst), "backup": backup}

    s = dst.read_text(errors="ignore")
    original = s
    marker_start = "systemctl start tun2socks.service"
    marker_hook = "/usr/local/bin/smart-multipath.sh || true"

    # Patch start path
    start_pat = '''                # Start the service
                systemctl start tun2socks.service
                logger -t $LOG_TAG "tun2socks service started successfully."'''
    start_rep = '''                # Start the service
                systemctl start tun2socks.service
                logger -t $LOG_TAG "tun2socks service started successfully."

                # Recompute multipath routes after proxy comes up
                /usr/local/bin/smart-multipath.sh || true'''
    if start_pat in s and "Recompute multipath routes after proxy comes up" not in s:
        s = s.replace(start_pat, start_rep)

    probe_pat = '''                # Ensure proxy remains stopped so you retain normal internet access
                systemctl stop tun2socks.service

                # Send warning notification to turn on Easy Proxy'''
    probe_rep = '''                # Ensure proxy remains stopped so you retain normal internet access
                systemctl stop tun2socks.service
                /usr/local/bin/smart-multipath.sh || true

                # Send warning notification to turn on Easy Proxy'''
    if probe_pat in s and probe_rep not in s:
        s = s.replace(probe_pat, probe_rep)

    down_pat = '''    if [ "$ACTION" = "down" ] || [ "$ACTION" = "pre-down" ]; then
        logger -t $LOG_TAG "Whitelisted network '$CONNECTION_ID' disconnecting. Stopping service."
        systemctl stop tun2socks.service
    fi'''
    down_rep = '''    if [ "$ACTION" = "down" ] || [ "$ACTION" = "pre-down" ]; then
        logger -t $LOG_TAG "Whitelisted network '$CONNECTION_ID' disconnecting. Stopping service."
        systemctl stop tun2socks.service
        /usr/local/bin/smart-multipath.sh || true
    fi'''
    if down_pat in s and down_rep not in s:
        s = s.replace(down_pat, down_rep)

    if s == original:
        # Already has hooks or custom format; if marker exists, unchanged.
        status = "unchanged" if marker_hook in s else "needs-manual-review"
        return {"name": "dispatcher_99", "status": status, "path": str(dst)}

    if dry_run:
        return {"name": "dispatcher_99", "status": "would-patch", "path": str(dst)}
    backup = backup_file(dst)
    tmp = dst.with_suffix(".tmp")
    tmp.write_text(s)
    os.chmod(tmp, 0o755)
    tmp.replace(dst)
    return {"name": "dispatcher_99", "status": "patched", "path": str(dst), "backup": backup}
