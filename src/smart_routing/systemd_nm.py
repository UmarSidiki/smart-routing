from __future__ import annotations

import shutil
from pathlib import Path
from datetime import datetime

from .fsutil import atomic_write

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
    "daemon_unit": {
        "src": RESOURCE_DIR / "smart-routing.service",
        "dst": Path("/etc/systemd/system/smart-routing.service"),
        "mode": 0o644,
    },
    "notify_path": {
        "src": RESOURCE_DIR / "smart-routing-notify.path",
        "dst": Path("/usr/lib/systemd/user/smart-routing-notify.path"),
        "mode": 0o644,
    },
    "notify_service": {
        "src": RESOURCE_DIR / "smart-routing-notify.service",
        "dst": Path("/usr/lib/systemd/user/smart-routing-notify.service"),
        "mode": 0o644,
    },
    "tun2socks_service": {
        "src": RESOURCE_DIR / "tun2socks.service",
        "dst": Path("/etc/systemd/system/tun2socks.service"),
        "mode": 0o644,
    },
}


def render_asset(src: Path) -> bytes:
    """Read an asset and fill in the real user's name and home folder."""
    from .config import user_home, user_name

    return (
        src.read_bytes()
        .replace(b"@USER_HOME@", str(user_home()).encode())
        .replace(b"@USER@", user_name().encode())
    )


def backup_file(path: Path) -> str | None:
    if not path.exists():
        return None
    ts = datetime.now().strftime("%Y%m%d-%H%M%S")
    backup = path.with_name(path.name + f".bak.smart-routing.{ts}")
    shutil.copy2(path, backup)
    return str(backup)


def install_bytes(dst: Path, content: bytes, mode: int, name: str, dry_run: bool = False) -> dict:
    """Put `content` at `dst`: unchanged if already right, otherwise back up and replace atomically.

    The one place that installs a system file, so every file gets the same safety.
    """
    if dst.exists() and dst.read_bytes() == content and (dst.stat().st_mode & 0o777) == mode:
        return {"name": name, "status": "unchanged", "path": str(dst)}
    if dry_run:
        return {"name": name, "status": "would-install", "path": str(dst)}
    dst.parent.mkdir(parents=True, exist_ok=True)
    backup = backup_file(dst)
    atomic_write(dst, content, mode)
    return {"name": name, "status": "installed", "path": str(dst), "backup": backup}


def install_asset(name: str, dry_run: bool = False) -> dict:
    spec = ASSETS[name]
    return install_bytes(spec["dst"], render_asset(spec["src"]), spec["mode"], name, dry_run)


def patch_99_tun2socks(dry_run: bool = False) -> dict:
    dst = Path("/etc/NetworkManager/dispatcher.d/99-tun2socks")
    resource = RESOURCE_DIR / "99-tun2socks.dispatcher"
    if not dst.exists():
        if dry_run:
            return {"name": "dispatcher_99", "status": "would-install", "path": str(dst)}
        dst.parent.mkdir(parents=True, exist_ok=True)
        backup = None
        atomic_write(dst, render_asset(resource), 0o755)
        return {"name": "dispatcher_99", "status": "installed", "path": str(dst), "backup": backup}

    s = dst.read_text(errors="ignore")
    original = s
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
    atomic_write(dst, s, 0o755)
    return {"name": "dispatcher_99", "status": "patched", "path": str(dst), "backup": backup}
