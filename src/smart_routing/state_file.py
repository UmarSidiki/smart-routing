"""What Smart Routing last did, kept where every program can read it.

Root writes `/run/smart-routing/state.json`. Anyone can read it. It holds the
last time routes were applied and the last proxy event. The app shows it
on the home screen, so a missed desktop banner never hides a problem.

It lives in /run, so it is empty after a restart. That is fine: it only
describes what just happened.
"""
from __future__ import annotations

import fcntl
import json
import os
import time
from pathlib import Path
from typing import Any, Callable

from .config import is_ipv4
from .fsutil import atomic_write

STATE_DIR = Path("/run/smart-routing")
STATE_PATH = STATE_DIR / "state.json"
# Changes only when a phone event is recorded. The alert service watches this
# file, not state.json, which also changes every few seconds for other reasons.
EVENT_MARKER_NAME = "last-event"
# The phone's address, found when the phone Wi-Fi or cable joins. The phone tunnel
# service reads it after the user's own settings. Root writes here, never into a home folder.
PHONE_ENV_NAME = "phone.env"

# Events the phone hook can record. Anything else is refused.
EVENTS = ("proxy-connected", "proxy-not-found", "proxy-no-gateway", "proxy-disconnected")
MAX_DETAIL = 200


def read() -> dict[str, Any]:
    """The saved state, or an empty dict when there is none or it is unreadable."""
    try:
        data = json.loads(STATE_PATH.read_text())
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def _ensure_dir() -> None:
    STATE_DIR.mkdir(parents=True, exist_ok=True)
    os.chmod(STATE_DIR, 0o755)


def _write(data: dict[str, Any]) -> None:
    _ensure_dir()
    atomic_write(STATE_PATH, json.dumps(data, indent=2, sort_keys=True) + "\n")


def _update(change: Callable[[dict[str, Any]], None]) -> None:
    """Read, change and write the state while holding a lock.

    The routing run and the service both write here, from different processes.
    Without the lock one could overwrite the other's update.
    """
    _ensure_dir()
    with (STATE_DIR / "state.lock").open("w") as lock:
        fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
        data = read()
        change(data)
        _write(data)


def _now() -> int:
    return int(time.time())


def clean_detail(text: str) -> str:
    """One short printable line. No control characters."""
    one_line = " ".join(str(text).split())
    return "".join(c for c in one_line if c.isprintable())[:MAX_DETAIL]


def record_apply(result: dict[str, Any]) -> None:
    """Remember the outcome of the last routing run. Never raises."""
    def change(data: dict[str, Any]) -> None:
        data["applied_at"] = _now()
        data["apply"] = {
            "ok": bool(result.get("ok")),
            "skipped": result.get("skipped", ""),
            "changes": [str(c) for c in result.get("changes", [])][:20],
            "warnings": [clean_detail(w) for w in result.get("warnings", [])][:20],
        }

    try:
        _update(change)
    except OSError:
        pass


def record_event(name: str, detail: str = "") -> bool:
    """Remember a proxy event. False when the name is not one we know."""
    if name not in EVENTS:
        return False
    def change(data: dict[str, Any]) -> None:
        data["last_event"] = {"name": name, "time": _now(), "detail": clean_detail(detail)}

    try:
        _update(change)
        atomic_write(STATE_DIR / EVENT_MARKER_NAME, f"{name}\n")  # a rename, so watchers see one clean change
    except OSError:
        return False
    return True


# A health result older than this is ignored. If the service dies, a paused
# connection must not stay paused forever.
HEALTH_MAX_AGE = 120


def record_health(unhealthy: list[str]) -> None:
    """Remember which connections are paused for having no internet. Never raises."""
    def change(data: dict[str, Any]) -> None:
        data["health"] = {"unhealthy": sorted(unhealthy), "checked_at": _now()}

    try:
        _update(change)
    except OSError:
        pass


def paused_connections(now: int | None = None) -> list[str]:
    """Connections the service paused recently. Empty when the result is old."""
    h = read().get("health")
    if not isinstance(h, dict):
        return []
    try:
        age = (now if now is not None else _now()) - int(h.get("checked_at", 0))
    except (TypeError, ValueError):
        return []
    names = h.get("unhealthy")
    if age > HEALTH_MAX_AGE or not isinstance(names, list):
        return []
    return [n for n in names if isinstance(n, str)]


AUTO_PAUSE_MAX_AGE = HEALTH_MAX_AGE


def record_auto_pause(paused: bool) -> None:
    """Remember that the app paused or resumed itself for having too few connections."""

    def change(data: dict[str, Any]) -> None:
        data["auto_pause"] = {"paused": bool(paused), "checked_at": _now()}

    try:
        _update(change)
    except OSError:
        pass


def auto_paused() -> bool:
    """True when Smart Routing paused itself for having too few connections. Empty when there is none."""
    d = read().get("auto_pause")
    if not isinstance(d, dict):
        return False
    try:
        age = _now() - int(d.get("checked_at", 0))
    except (TypeError, ValueError):
        return False
    if age > AUTO_PAUSE_MAX_AGE:
        return False
    return bool(d.get("paused"))


def set_manual_override(on: bool) -> None:
    """The person chose to start sharing even with a single connection. True until they pick again."""
    try:
        _ensure_dir()
        atomic_write(STATE_DIR / "manual-override", "1\n" if on else "")
    except OSError:
        pass


def manual_override() -> bool:
    """Has the person chosen to start sharing anyway (for example with one connection)?"""
    try:
        return (STATE_DIR / "manual-override").exists()
    except OSError:
        return False


def record_phone_address(ip: str) -> bool:
    """Remember the proxy's address for the tunnel service. False if it is not a plain IPv4 address."""
    if not is_ipv4(ip):
        return False
    try:
        _ensure_dir()
        atomic_write(STATE_DIR / PHONE_ENV_NAME, f'PROXY_IP="{ip}"\n')
    except OSError:
        return False
    return True
