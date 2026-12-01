"""A support summary a person can paste into a bug report.

It answers the questions maintainers always ask (which distribution, which
desktop, what did Smart Routing decide, what do the logs say) and hides what a
person would not want to post: Wi-Fi names, hardware addresses, public internet
addresses and their user name.
"""
from __future__ import annotations

import ipaddress
import os
import platform
import re
import shutil
import subprocess
import time
from typing import Any

from . import __version__, notify, program_files
from .installer import detect_os

MAC_RE = re.compile(r"\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\b")
IPV4_RE = re.compile(r"\b(?:\d{1,3}\.){3}\d{1,3}\b")
IPV6_RE = re.compile(r"(?<![\w:])(?:[0-9A-Fa-f]{0,4}:){2,7}[0-9A-Fa-f]{0,4}(?![\w:])")
# Wi-Fi names often hold apostrophes ("Alex's Pixel 8"), so take everything up to the LAST quote
# on the line. Hiding a little too much is the safe mistake.
NETWORK_NAME_RE = re.compile(
    r"""(network|Wi-Fi|SSID|connection)(\s+)(?:'(.+)'|"(.+)")""",
    re.IGNORECASE,
)


def _keep_ip(match: re.Match) -> str:
    text = match.group(0)
    try:
        ip = ipaddress.ip_address(text)
    except ValueError:
        return text  # not an address (for example a version number like 1.2.3.4.5)
    # A home network's own addresses say little. Anything else is public.
    # Only a really public address says something about a person. Home networks,
    # shared carrier addresses (100.64.x), loopback and link-local do not.
    return "<public-ip>" if ip.is_global else text


def _hide_ipv6(match: re.Match) -> str:
    text = match.group(0)
    try:
        ipaddress.IPv6Address(text)
    except ValueError:
        return text  # a clock time such as 12:34:56 is not an address
    return "<ipv6>"


def redact(text: str, user: str = "", home: str = "") -> str:
    """Hide what a person would not want to post."""
    text = MAC_RE.sub("xx:xx:xx:xx:xx:xx", text)
    text = IPV6_RE.sub(_hide_ipv6, text)
    text = IPV4_RE.sub(_keep_ip, text)
    text = NETWORK_NAME_RE.sub(lambda m: f"{m.group(1)}{m.group(2)}" + ("'<name>'" if m.group(3) is not None else '"<name>"'), text)
    if home and home not in ("/", ""):
        text = text.replace(home, "~")
    if user and len(user) >= 3 and user != "root":
        text = re.sub(rf"\b{re.escape(user)}\b", "<user>", text)
    return text


def _run(cmd: list[str], timeout: float = 8.0) -> str:
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired):
        return ""
    return (p.stdout or "").strip()


def _os_name() -> str:
    return detect_os().get("name") or platform.system()


def _age(then: Any) -> str:
    try:
        seconds = int(time.time()) - int(then)
    except (TypeError, ValueError):
        return "never"
    if seconds < 90:
        return f"{max(seconds, 0)} seconds ago"
    if seconds < 5400:
        return f"{seconds // 60} minutes ago"
    return f"{seconds // 3600} hours ago"


def collect(status: dict[str, Any] | None = None) -> str:
    """Build the report as plain text. Not yet redacted."""
    from .status import get_status_data

    data = status if status is not None else get_status_data()
    plan = data.get("plan", {})
    cfg = data.get("config", {})
    lines = [
        "Smart Routing report",
        f"Version: {__version__}",
        f"Program files: {program_files.state()}",
        f"System: {_os_name()}, kernel {platform.release()}, Python {platform.python_version()}",
        f"Desktop: {os.environ.get('XDG_CURRENT_DESKTOP', 'unknown')} ({os.environ.get('XDG_SESSION_TYPE', 'unknown')})",
        "",
        "Tools: " + ", ".join(f"{t}={'yes' if shutil.which(t) else 'no'}"
                              for t in ("ip", "iw", "nmcli", "busctl", "pkexec", "systemctl", "tun2socks")),
        f"Background service: {_run(['systemctl', 'is-active', 'smart-routing.service']) or 'unknown'}",
        "Alert watcher: " + ("set up" if _run(["systemctl", "--global", "is-enabled", "smart-routing-notify.path"]) == "enabled" else "not set up"),
        f"Alert program running: {'yes' if notify.server_present() else 'no'}; Do Not Disturb: {notify.do_not_disturb()}",
        "",
        f"Smart Routing is {'on' if data.get('enabled', True) else 'off'}",
        f"Proxy mode: {cfg.get('proxy_mode', 'auto')}; proxy tunnel up: {plan.get('tun_up', False)}",
        f"Pause connections with no internet: {cfg.get('health_check', 'on')}; desktop alerts: {cfg.get('desktop_alerts', 'on')}",
        "Sharing: " + (", ".join(f"{u.get('name')} (share {u.get('weight', 1)})" for u in plan.get("uplinks", [])) or "none"),
        f"Paused: {', '.join(plan.get('unhealthy', [])) or 'none'}; switched off: {', '.join(plan.get('switched_off', [])) or 'none'}",
        f"Last routing run: {_age(data.get('applied_at'))}",
    ]
    ev = data.get("last_event")
    lines.append(f"Last proxy event: {ev.get('name')} ({_age(ev.get('time'))})" if ev else "Last proxy event: none")
    for w in plan.get("warnings", []):
        lines.append(f"Warning: {w}")
    ipv6 = data.get("ipv6_risk")
    lines.append("IPv6 bypass risk: " + ("yes" if ipv6 else "no"))
    lines += ["", "Recent log lines:"]
    logs = _run(["journalctl", "-t", "smart-multipath", "-t", "tun2socks-automator", "--no-pager", "-n", "40", "-o", "short"])
    lines.append(logs or "(none, or this account cannot read the system log)")
    return "\n".join(lines)


def render(status: dict[str, Any] | None = None) -> str:
    """The report, ready to paste: redacted."""
    from .config import user_home, user_name

    return redact(collect(status), user=user_name(), home=str(user_home())) + "\n"
