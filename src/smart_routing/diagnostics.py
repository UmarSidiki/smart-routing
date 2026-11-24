from __future__ import annotations

import shutil
import subprocess
from pathlib import Path

from .config import DEFAULT_CONFIG_FILE, DEFAULT_WEIGHTS_FILE, Tun2SocksConfig
from .discovery import build_route_plan, get_default_routes, route_get


def _run(cmd: list[str], timeout: float = 8.0) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)


def check_dependencies() -> list[dict]:
    checks = []
    binaries = ["python3", "ip", "systemctl", "pkexec", "journalctl"]
    # tun2socks is only for the phone proxy. nmcli is only for the IPv6 fix.
    optional = ["tun2socks", "nmcli"]
    for b in binaries + optional:
        path = shutil.which(b)
        checks.append({"name": b, "ok": bool(path), "path": path or "", "kind": "binary", "optional": b in optional})
    # PyQt6
    try:
        import PyQt6  # noqa: F401
        checks.append({"name": "PyQt6", "ok": True, "path": "importable", "kind": "python"})
    except Exception as e:
        checks.append({"name": "PyQt6", "ok": False, "path": str(e), "kind": "python"})
    return checks


def check_files() -> list[dict]:
    required = [
        "/usr/local/bin/smart-multipath.sh",
        "/etc/sysctl.d/99-multipath.conf",
        "/etc/NetworkManager/dispatcher.d/90-smart-multipath",
        DEFAULT_CONFIG_FILE,
        "/usr/local/bin/smart-routing",
    ]
    # Only needed for a phone proxy.
    optional = [
        "/etc/NetworkManager/dispatcher.d/99-tun2socks",
        "/etc/systemd/system/tun2socks.service",
    ]
    out = []
    for f in required + optional:
        p = Path(f)
        out.append({"path": f, "exists": p.exists(), "optional": f in optional,
                    "mode": oct(p.stat().st_mode & 0o777) if p.exists() else ""})
    return out


def verify_system(config: Tun2SocksConfig | None = None, weights_file: str | Path | None = None) -> dict:
    cfg = config or Tun2SocksConfig.load(DEFAULT_CONFIG_FILE)
    plan = build_route_plan(cfg, weights_file or DEFAULT_WEIGHTS_FILE)
    routes = get_default_routes()
    rp = _run(["sysctl", "-n", "net.ipv4.conf.all.rp_filter"]).stdout.strip()
    rp_def = _run(["sysctl", "-n", "net.ipv4.conf.default.rp_filter"]).stdout.strip()
    hashp = _run(["sysctl", "-n", "net.ipv4.fib_multipath_hash_policy"]).stdout.strip()
    proxy_ip = plan.proxy_ip or cfg.proxy_ip
    proxy_route = route_get(proxy_ip) if proxy_ip else ""

    checks = []
    checks.append({"name": "rp_filter.all==2", "ok": rp == "2", "detail": rp})
    checks.append({"name": "rp_filter.default==2", "ok": rp_def == "2", "detail": rp_def})
    checks.append({"name": "fib_multipath_hash_policy==1", "ok": hashp == "1", "detail": hashp})
    checks.append({"name": "config valid", "ok": len(cfg.validate()) == 0, "detail": "; ".join(cfg.validate())})

    metric10 = [r for r in routes if r.get("metric") == 10]
    if len(plan.uplinks) >= 2:
        ok = len(metric10) == 1 and isinstance(metric10[0].get("nexthops"), list) and len(metric10[0]["nexthops"]) >= 2
        checks.append({"name": "metric10 multipath", "ok": ok, "detail": str(metric10[:1])})
    elif len(plan.uplinks) == 1:
        ok = len(metric10) >= 1
        checks.append({"name": "metric10 single default", "ok": ok, "detail": str(metric10[:1])})
    else:
        checks.append({"name": "metric10 absent when no uplinks", "ok": len(metric10) == 0, "detail": str(metric10[:1])})

    if proxy_ip and plan.tun_up and plan.proxy_underlying:
        checks.append({"name": "proxy route avoids tun", "ok": f"dev {cfg.tun_interface}" not in proxy_route, "detail": proxy_route})
    if proxy_ip and plan.tun_up and plan.proxy_underlying:
        host = _run(["ip", "-4", "route", "show", f"{proxy_ip}/32"]).stdout.strip()
        checks.append({"name": "proxy host route present", "ok": bool(host), "detail": host})

    return {
        "ok": all(c["ok"] for c in checks),
        "checks": checks,
        "plan": plan.to_dict(),
        "default_routes": routes,
        "proxy_route": proxy_route,
    }
