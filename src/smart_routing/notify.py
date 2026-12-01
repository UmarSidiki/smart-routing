"""Desktop alerts, sent from inside the user's own session.

The proxy hook runs as root and records what happened (state_file.py). A small
user service wakes up when that file changes and runs `smart-routing notify`.
This module sends the banner with the standard desktop notification service
(org.freedesktop.Notifications) through `busctl`, which ships with systemd. No
extra software is needed, and no root-to-user hop.

A banner is a bonus, never the only signal. The app always shows the same
event on its home screen. So every failure here is quiet and honest: it says
what happened, and nothing depends on it.
"""
from __future__ import annotations

import os
import subprocess
from pathlib import Path
from typing import Any

from . import plain, state_file
from .config import user_home

APP_NAME = "Smart Routing"
DESKTOP_ENTRY = "smart-routing"  # lets the desktop list the app under Notification settings
SERVICE = "org.freedesktop.Notifications"
PATH = "/org/freedesktop/Notifications"

LOW, NORMAL, CRITICAL = 0, 1, 2

# Event name -> (title, urgency). Disconnecting is not worth a banner.
ALERTS = {
    "proxy-connected": ("Proxy connected", LOW),
    "proxy-not-found": ("Proxy not running", CRITICAL),
    "proxy-no-gateway": ("Proxy network problem", NORMAL),
}

SHOWN, OFF, NOTHING_NEW, NOT_AN_ALERT, NO_SERVER, FAILED = "shown", "off", "nothing-new", "not-an-alert", "no-server", "failed"


def _bus(*args: str, timeout: float = 5.0) -> subprocess.CompletedProcess | None:
    try:
        return subprocess.run(["busctl", "--user", *args], capture_output=True, text=True, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired):
        return None


def server_present() -> bool:
    """Is a desktop notification service running in this session?"""
    p = _bus("call", SERVICE, PATH, SERVICE, "GetServerInformation")
    return bool(p and p.returncode == 0)


def do_not_disturb() -> str:
    """"on", "off" or "unknown". Best effort: each desktop does this its own way."""
    # KDE Plasma and a few others expose a standard property.
    p = _bus("get-property", SERVICE, PATH, SERVICE, "Inhibited")
    if p and p.returncode == 0 and p.stdout.split()[:1] == ["b"]:
        return "on" if p.stdout.split()[1] == "true" else "off"
    # GNOME keeps it in a setting. Only trust it on GNOME: the setting exists elsewhere too.
    desktop = os.environ.get("XDG_CURRENT_DESKTOP", "").upper()
    if "GNOME" in desktop:
        try:
            g = subprocess.run(
                ["gsettings", "get", "org.gnome.desktop.notifications", "show-banners"],
                capture_output=True, text=True, timeout=3,
            )
            if g.returncode == 0:
                return "off" if g.stdout.strip() == "true" else "on"
        except (OSError, subprocess.TimeoutExpired):
            pass
    return "unknown"


def send(title: str, body: str, urgency: int = NORMAL, icon: str = "network-wired") -> bool:
    """Show one banner. True when the desktop accepted it."""
    p = _bus(
        "call", SERVICE, PATH, SERVICE, "Notify", "susssasa{sv}i",
        APP_NAME, "0", icon, title, body,
        "0",                                                      # no action buttons
        "2", "urgency", "y", str(urgency), "desktop-entry", "s", DESKTOP_ENTRY,
        "8000",                                                   # milliseconds
    )
    return bool(p and p.returncode == 0)


def _seen_path() -> Path:
    base = os.environ.get("XDG_STATE_HOME") or str(user_home() / ".local/state")
    return Path(base) / "smart-routing" / "last-alert"


def _last_seen() -> int:
    try:
        return int(_seen_path().read_text().strip())
    except (OSError, ValueError):
        return 0


def _remember(time_: int) -> None:
    try:
        p = _seen_path()
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(f"{time_}\n")
    except OSError:
        pass


def run_pending(alerts_on: bool = True) -> dict[str, Any]:
    """Show a banner for the newest proxy event, once. Never raises."""
    event = state_file.read().get("last_event")
    if not isinstance(event, dict) or not isinstance(event.get("time"), int):
        return {"result": NOTHING_NEW}
    if event["time"] <= _last_seen():
        return {"result": NOTHING_NEW}
    _remember(event["time"])  # whatever happens next, do not repeat it
    alert = ALERTS.get(event.get("name", ""))
    if alert is None:
        return {"result": NOT_AN_ALERT}
    if not alerts_on:
        return {"result": OFF}
    if not server_present():
        return {"result": NO_SERVER}
    title, urgency = alert
    return _deliver(title, plain.describe_event(event), urgency)


def _deliver(title: str, body: str, urgency: int) -> dict[str, Any]:
    """Show one banner and report what we know. Assumes a notification service is present."""
    dnd = do_not_disturb()
    return {"result": SHOWN if send(title, body, urgency) else FAILED, "do_not_disturb": dnd}


def send_test() -> dict[str, Any]:
    """Send a test banner and report honestly what we know."""
    if not server_present():
        return {"result": NO_SERVER}
    return _deliver("Smart Routing test", "This is a test alert. If you can read this, alerts work.", NORMAL)
