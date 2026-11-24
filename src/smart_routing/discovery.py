from __future__ import annotations

import ipaddress
import json
import re
import subprocess
from typing import Any

from .config import detect_proxy, load_weights
from .models import InterfaceInfo, RoutePlan, Uplink

# Wired, USB, Wi-Fi and mobile broadband adapters. Docker, bridges, VPNs and
# tunnels do not match, so they are never treated as connections.
CANDIDATE_RE = re.compile(r"^(eno|enp|ens|eth|usb|wlan|wlp|wwan)")


def _run(cmd: list[str], timeout: float = 5.0) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)


def _ip_json(args: list[str]) -> Any:
    p = _run(["ip", "-j"] + args)
    if p.returncode != 0 or not p.stdout.strip():
        return []
    try:
        return json.loads(p.stdout)
    except Exception:
        return []


def is_candidate_iface(name: str) -> bool:
    return bool(CANDIDATE_RE.match(name))


def get_interfaces() -> list[InterfaceInfo]:
    links = _ip_json(["link", "show"])
    addrs = _ip_json(["-4", "addr", "show"])
    addr_map: dict[str, list[str]] = {}
    for a in addrs:
        ifn = a.get("ifname")
        ips = [i.get("local") for i in a.get("addr_info", []) if i.get("family") == "inet" and i.get("local")]
        if ifn:
            addr_map[ifn] = ips
    infos = []
    for l in links:
        name = l.get("ifname", "")
        if not name:
            continue
        state = l.get("operstate", "UNKNOWN")
        flags = set(l.get("flags", []))
        if "UP" in flags and state == "UNKNOWN":
            state = "UP"
        infos.append(
            InterfaceInfo(
                name=name,
                state=state,
                ipv4=addr_map.get(name, []),
                gateway=get_default_gateway(name),
                is_candidate=is_candidate_iface(name),
                is_tun=name.startswith("tun") or l.get("linkinfo", {}).get("info_kind") == "tun",
            )
        )
    return infos


def pick_gateway(routes: list[dict[str, Any]]) -> str | None:
    """The gateway of an adapter's own default route.

    Skips multipath routes (Smart Routing's shared route lists every
    connection's gateway, so its first "via" can belong to another adapter).
    Prefers the lowest metric.
    """
    own = [r for r in routes if r.get("gateway") and "nexthops" not in r]
    if not own:
        return None
    return min(own, key=lambda r: r.get("metric", 0)).get("gateway")


def get_default_gateway(iface: str) -> str | None:
    return pick_gateway(_ip_json(["-4", "route", "show", "default", "dev", iface]))


def iface_up(name: str, interfaces: list[InterfaceInfo] | None = None) -> bool:
    infos = interfaces or get_interfaces()
    for i in infos:
        if i.name == name:
            return i.state in {"UP", "UNKNOWN"} and bool(i.ipv4) or i.state in {"UP", "UNKNOWN"}
    return False


def ip_in_iface_subnet(iface: str, ipaddr: str) -> bool:
    try:
        target = ipaddress.ip_address(ipaddr)
    except Exception:
        return False
    p = _run(["ip", "-4", "-o", "addr", "show", "dev", iface])
    if p.returncode != 0:
        return False
    for line in p.stdout.splitlines():
        parts = line.split()
        if len(parts) < 4:
            continue
        cidr = parts[3]
        try:
            if target in ipaddress.ip_interface(cidr).network:
                return True
        except Exception:
            pass
    return False


def find_proxy_underlying(proxy_ip: str, tun_interface: str = "tun0") -> str | None:
    if not proxy_ip:
        return None
    p = _run(["ip", "-4", "route", "get", proxy_ip])
    if p.returncode == 0:
        m = re.search(r"\bdev\s+(\S+)", p.stdout)
        dev = m.group(1) if m else None
        if dev and dev != tun_interface and is_candidate_iface(dev):
            return dev
    infos = get_interfaces()
    for i in infos:
        if not is_candidate_iface(i.name):
            continue
        if i.state not in {"UP", "UNKNOWN"}:
            continue
        if ip_in_iface_subnet(i.name, proxy_ip):
            return i.name
    for i in infos:
        if i.name.startswith("wlan") and i.state in {"UP", "UNKNOWN"} and i.gateway:
            return i.name
    return None


def get_default_routes() -> list[dict[str, Any]]:
    return _ip_json(["-4", "route", "show", "default"])


def route_get(target: str) -> str:
    p = _run(["ip", "-4", "route", "get", target])
    return (p.stdout or p.stderr).strip()


def build_route_plan(config, weights_path: str = "/etc/smart-multipath.weights") -> RoutePlan:
    weights = load_weights(weights_path)
    interfaces = get_interfaces()
    tun_if = config.tun_interface or "tun0"
    tun = next((i for i in interfaces if i.name == tun_if), None)
    mode = getattr(config, "proxy_mode", "auto") or "auto"
    # Mode "off" ignores the phone tunnel completely.
    tun_exists = bool(tun and tun.state in {"UP", "UNKNOWN"}) and mode != "off"
    proxy_ip = config.proxy_ip
    if tun_exists and not proxy_ip and mode == "auto":
        found = detect_proxy()
        proxy_ip = found["ip"] if found else ""
    # Only use the tunnel when we know the proxy it leads to. Without that we
    # cannot protect it from looping, and it may be an unrelated VPN.
    tun_up = tun_exists and bool(proxy_ip)
    plan = RoutePlan(proxy_ip=proxy_ip or None, tun_up=tun_up, proxy_mode=mode)
    if tun_exists and not proxy_ip and mode == "manual":
        plan.warnings.append(
            f"Phone proxy is set to Manual but has no address, so {tun_if} is not used."
        )

    if tun_up and proxy_ip:
        underlying = find_proxy_underlying(proxy_ip, tun_if)
        plan.proxy_underlying = underlying
        if underlying:
            under_info = next((i for i in interfaces if i.name == underlying), None)
            plan.proxy_gateway = under_info.gateway if under_info else get_default_gateway(underlying)
        else:
            plan.warnings.append(f"Could not find the Wi-Fi that reaches your phone proxy ({proxy_ip}).")

    for i in interfaces:
        if not is_candidate_iface(i.name):
            continue
        if i.state not in {"UP", "UNKNOWN"}:
            continue
        if not i.ipv4:
            continue
        if not i.gateway:
            continue
        if tun_up and plan.proxy_underlying and i.name == plan.proxy_underlying:
            i.role = "proxy-underlying-excluded"
            continue
        if weights.get(i.name) == 0:
            i.role = "switched-off"
            plan.switched_off.append(i.name)
            continue
        w = max(1, int(weights.get(i.name, 1)))
        i.weight = w
        i.role = "uplink"
        plan.uplinks.append(Uplink(name=i.name, gateway=i.gateway, weight=w))

    if tun_up and weights.get(tun_if) == 0:
        plan.switched_off.append(tun_if)
    elif tun_up:
        w = max(1, int(weights.get(tun_if, 1)))
        plan.uplinks.append(Uplink(name=tun_if, gateway=None, weight=w, dev_only=True))

    plan.actions = describe_plan(plan)
    return plan


def describe_plan(plan: RoutePlan) -> list[str]:
    actions = []
    if plan.tun_up and plan.proxy_ip and plan.proxy_underlying:
        gw = plan.proxy_gateway
        if gw:
            actions.append(f"pin {plan.proxy_ip}/32 via {gw} dev {plan.proxy_underlying} metric 5")
        else:
            actions.append(f"pin {plan.proxy_ip}/32 dev {plan.proxy_underlying} metric 5")
    elif not plan.tun_up and plan.proxy_ip:
        actions.append(f"remove stale {plan.proxy_ip}/32 host route if present")
    if len(plan.uplinks) >= 2:
        nh = ", ".join([f"{u.name}(w={u.weight})" for u in plan.uplinks])
        actions.append(f"install multipath default metric {plan.metric}: {nh}")
    elif len(plan.uplinks) == 1:
        u = plan.uplinks[0]
        if u.dev_only:
            actions.append(f"install single default metric {plan.metric} dev {u.name}")
        else:
            actions.append(f"install single default metric {plan.metric} via {u.gateway} dev {u.name}")
    else:
        actions.append(f"no uplinks available; no metric {plan.metric} default installed")
    return actions
