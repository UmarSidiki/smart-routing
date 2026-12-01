"""IPv6 bypass check.

The proxy tunnel only carries IPv4. If the connection that reaches the proxy has a public IPv6
address, sites that prefer IPv6 can go around the tunnel.
"""
from __future__ import annotations

import json
import subprocess


def _run(cmd: list[str], timeout: float = 8.0) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)


def has_global_ipv6(iface: str) -> bool:
    try:
        p = _run(["ip", "-j", "-6", "addr", "show", "dev", iface, "scope", "global"])
        data = json.loads(p.stdout or "[]")
    except Exception:
        return False
    return any(
        a.get("family") == "inet6"
        for entry in data
        for a in entry.get("addr_info", [])
    )


def connection_name(iface: str) -> str:
    try:
        p = _run(["nmcli", "-g", "GENERAL.CONNECTION", "device", "show", iface])
        return p.stdout.strip()
    except Exception:
        return ""


def check(plan: dict) -> dict | None:
    """Return details when the bypass risk exists, otherwise None."""
    iface = plan.get("proxy_underlying")
    if not plan.get("tun_up") or not iface:
        return None
    if not has_global_ipv6(iface):
        return None
    name = connection_name(iface)
    if not name or name == "--":
        return None
    return {"interface": iface, "connection": name}


def fix(connection: str, iface: str) -> tuple[bool, str]:
    """Turn IPv6 off for one NetworkManager profile and apply it right away."""
    if not connection or connection.startswith("-"):
        return False, "No Wi-Fi profile name given."
    p = _run(["nmcli", "connection", "modify", connection, "ipv6.method", "disabled"])
    if p.returncode != 0:
        return False, (p.stderr or p.stdout).strip()
    _run(["nmcli", "device", "reapply", iface])
    return True, f"IPv6 is now off for {connection}."
