from __future__ import annotations

import ipaddress
import json
import re
import subprocess
from typing import Any

from . import state_file
from .config import detect_proxy, load_weights, load_whitelist
from .models import InterfaceInfo, RoutePlan, Uplink
from .names import display_names, is_wifi_name
from .plain import paused_sentence

# Wired, USB, Bluetooth, Wi-Fi and mobile broadband. Docker, bridges, VPNs and
# tunnels do not match, so they are never treated as connections.
# Legacy names: eth, usb, wlan, wwan. Predictable names: eno/enp/ens/enx/end,
# wlo/wlp/wls/wlx (a second Wi-Fi is often wlx...), wwo/wwp/wws/wwx.
CANDIDATE_RE = re.compile(
    r"^(?:eth\d+|usb\d+|bnep\d+|en[dopsx]|wl(?:an|[opsx])|ww(?:an|[opsx]))"
)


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
    """True when the adapter's link is up. An address is not required."""
    infos = get_interfaces() if interfaces is None else interfaces
    return any(i.name == name and _up(i) for i in infos)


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


def _up(info: InterfaceInfo) -> bool:
    return info.state in {"UP", "UNKNOWN"}


def parse_iw_dev(text: str) -> dict[str, str]:
    """Read interface to network-name pairs from `iw dev` output."""
    current = ""
    out: dict[str, str] = {}
    for raw in text.splitlines():
        line = raw.strip()
        if line.startswith("Interface "):
            current = line.split(None, 1)[1].strip()
        elif current and line.lower().startswith("ssid "):
            out[current] = line.split(None, 1)[1].strip()
    return out


def wifi_ssids() -> dict[str, str]:
    """Network name for each Wi-Fi adapter that is connected. Empty if `iw` is missing."""
    try:
        p = _run(["iw", "dev"], timeout=3)
    except Exception:
        return {}
    if p.returncode != 0 and not (p.stdout or "").strip():
        return {}
    return parse_iw_dev(p.stdout or "")


def connected_wifis(interfaces: list[InterfaceInfo] | None = None) -> list[tuple[str, str]]:
    """(adapter, network name) for every Wi-Fi connection, connected or not."""
    ssids = wifi_ssids()
    infos = interfaces if interfaces is not None else get_interfaces()
    return [(i.name, ssids.get(i.name, "")) for i in infos if is_wifi_name(i.name)]


def gateways_by_device(routes: list[dict[str, Any]]) -> dict[str, str]:
    """Each connection's own gateway.

    A shared route lists every connection. Its first gateway belongs to only
    one of them, so it is used only when that connection has no route of its own.
    """
    own: dict[str, str] = {}
    shared: dict[str, str] = {}
    for route in routes:
        hops = route.get("nexthops")
        if hops:
            for hop in hops:
                dev, gw = hop.get("dev"), hop.get("gateway")
                if dev and gw:
                    shared.setdefault(dev, gw)
            continue
        dev, gw = route.get("dev"), route.get("gateway")
        if dev and gw:
            own.setdefault(dev, gw)
    for dev, gw in shared.items():
        own.setdefault(dev, gw)
    return own


def find_proxy_underlying(
    proxy_ip: str,
    tun_interface: str = "tun0",
    preferred: str = "auto",
    interfaces: list[InterfaceInfo] | None = None,
    ssids: dict[str, str] | None = None,
    known_names: list[str] | None = None,
) -> str | None:
    """The real connection that reaches the proxy.

    A second Wi-Fi must not be guessed. The proxy's own network wins: the
    adapter you chose, then the one whose address range contains the proxy,
    then a Wi-Fi whose name is on the known proxy list, then the route to the
    proxy, then the only Wi-Fi that is connected.
    """
    if not proxy_ip:
        return None
    infos = interfaces if interfaces is not None else get_interfaces()
    up = [
        i for i in infos
        if i.name != tun_interface and is_candidate_iface(i.name) and _up(i)
    ]
    by_name = {i.name: i for i in up}
    choice = (preferred or "auto").strip()
    if choice and choice != "auto" and choice in by_name:
        return choice

    def subnet_hits() -> list[str]:
        return [i.name for i in up if ip_in_iface_subnet(i.name, proxy_ip)]

    hits = subnet_hits()
    if len(hits) == 1:
        return hits[0]
    if len(hits) > 1:
        wifi_hits = [n for n in hits if is_wifi_name(n)]
        if len(wifi_hits) == 1:
            return wifi_hits[0]

    known = {(n or "").strip().casefold() for n in (known_names or []) if (n or "").strip()}
    names = ssids if ssids is not None else (wifi_ssids() if known else {})
    if known:
        named = [
            i.name for i in up
            if is_wifi_name(i.name) and i.gateway and names.get(i.name, "").strip().casefold() in known
        ]
        if len(named) == 1:
            return named[0]

    p = _run(["ip", "-4", "route", "get", proxy_ip])
    if p.returncode == 0:
        m = re.search(r"\bdev\s+(\S+)", p.stdout or "")
        dev = m.group(1) if m else None
        if dev and dev in by_name:
            # Trust the route only when the proxy is on that connection, or it
            # is the only connection. Otherwise the default route points at
            # whichever connection the computer is using for everything else.
            if dev in hits or len([i for i in up if i.gateway]) == 1:
                return dev

    gated = [i for i in up if is_wifi_name(i.name) and i.gateway]
    if len(gated) == 1:
        return gated[0].name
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
            f"The proxy is set to Manual but has no address, so {tun_if} is not used."
        )

    if tun_up and proxy_ip:
        preferred = getattr(config, "proxy_wifi", "auto") or "auto"
        known = load_whitelist()
        underlying = find_proxy_underlying(
            proxy_ip,
            tun_if,
            preferred=preferred,
            interfaces=interfaces,
            known_names=known,
        )
        plan.proxy_underlying = underlying
        if underlying:
            under_info = next((i for i in interfaces if i.name == underlying), None)
            plan.proxy_gateway = under_info.gateway if under_info else get_default_gateway(underlying)
            chosen = (preferred or "auto").strip()
            up_names = {i.name for i in interfaces if _up(i)}
            if chosen not in ("", "auto") and chosen not in up_names:
                label = display_names([underlying]).get(underlying, underlying)
                plan.warnings.append(
                    f"The connection you chose for the proxy is not connected. Using {label} instead."
                )
        else:
            plan.warnings.append(
                "Could not find the connection that reaches your proxy. "
                "Join the proxy's network, or pick that connection in Settings."
            )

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

    # Without a known path to the phone, sharing the tunnel can loop. Leave it out.
    protected = bool(plan.proxy_underlying)
    if tun_up and weights.get(tun_if) == 0:
        plan.switched_off.append(tun_if)
    elif tun_up and protected:
        w = max(1, int(weights.get(tun_if, 1)))
        plan.uplinks.append(Uplink(name=tun_if, gateway=None, weight=w, dev_only=True))

    _pause_unhealthy(plan, config)
    plan.actions = describe_plan(plan)
    return plan


def _pause_unhealthy(plan: RoutePlan, config) -> None:
    """Leave out connections the health check found without internet.

    Only when the check is on. Never leaves the plan with no connection at all.
    """
    if getattr(config, "health_check", "on") == "off" or len(plan.uplinks) < 2:
        return
    paused = set(state_file.paused_connections())
    kept = [u for u in plan.uplinks if u.name not in paused]
    if not kept or len(kept) == len(plan.uplinks):
        return
    plan.unhealthy = [u.name for u in plan.uplinks if u.name in paused]
    plan.uplinks = kept
    names = display_names(plan.unhealthy)
    for n in plan.unhealthy:
        plan.warnings.append(paused_sentence(names.get(n, n)))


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
