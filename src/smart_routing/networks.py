"""The networks saved on this computer, and which of them have a proxy.

Settings lets a person tick the networks where their proxy is, instead of
typing names. When one of those networks connects, the proxy tunnel can start
by itself.

Starting a proxy on any network that happens to answer would be unsafe: a
stranger's network could run a proxy on the same port and receive all your
traffic. So nothing here switches a proxy on by itself. The scan only reports
which connected networks answer. The person ticks the ones they trust.
"""
from __future__ import annotations

import subprocess
from typing import Any, Callable

from . import health
from .discovery import get_default_gateway

# NetworkManager connection types a person would pick: Wi-Fi and cable.
KINDS = {
    "802-11-wireless": "Wi-Fi", "wifi": "Wi-Fi",
    "802-3-ethernet": "Cable", "ethernet": "Cable",
}
SCAN_TIMEOUT = 2.0


def split_terse(line: str) -> list[str]:
    """Split one line of `nmcli -t` output. A colon or backslash inside a name is escaped with a backslash."""
    fields, cur, esc = [], [], False
    for ch in line:
        if esc:
            cur.append(ch)
            esc = False
        elif ch == "\\":
            esc = True
        elif ch == ":":
            fields.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
    fields.append("".join(cur))
    return fields


def parse_connections(text: str) -> list[dict[str, Any]]:
    """Wi-Fi and cable networks from `nmcli -t -f NAME,TYPE,DEVICE,STATE connection show`.

    One entry per name (a Wi-Fi saved several times counts once). A network that is
    connected now comes first, then the rest by name.
    """
    seen: dict[str, dict[str, Any]] = {}
    for raw in text.splitlines():
        parts = split_terse(raw)
        if len(parts) < 4:
            continue
        name, ctype, device, state = (p.strip() for p in parts[:4])
        kind = KINDS.get(ctype)
        if not name or not kind:
            continue
        active = bool(device) and state == "activated"
        entry = {"name": name, "kind": kind, "device": device if active else "", "active": active}
        if name not in seen or (active and not seen[name]["active"]):
            seen[name] = entry
    return sorted(seen.values(), key=lambda e: (not e["active"], e["name"].casefold()))


def saved_networks() -> list[dict[str, Any]]:
    """The networks NetworkManager knows. Empty when it is not installed or not running."""
    try:
        p = subprocess.run(
            ["nmcli", "-t", "-f", "NAME,TYPE,DEVICE,STATE", "connection", "show"],
            capture_output=True, text=True, timeout=8,
        )
    except (OSError, subprocess.TimeoutExpired):
        return []
    return parse_connections(p.stdout) if p.returncode == 0 else []


def find_proxies(
    ports: list[int],
    connections: list[dict[str, Any]] | None = None,
    gateway: Callable[[str], str | None] = get_default_gateway,
    probe: Callable[[str, str, int, float], bool] = health.tcp_probe,
) -> list[dict[str, Any]]:
    """Which connected networks have something answering on a proxy port at their gateway.

    This is a plain TCP connect, bound to each connection on its own, with no data
    sent. It reports. It never turns a proxy on.
    """
    found = []
    for c in (connections if connections is not None else saved_networks()):
        if not c.get("active") or not c.get("device"):
            continue
        gw = gateway(c["device"])
        if not gw:
            continue
        for port in ports:
            if probe(c["device"], gw, port, SCAN_TIMEOUT):
                found.append({"name": c["name"], "device": c["device"], "address": gw, "port": port})
                break
    return found
