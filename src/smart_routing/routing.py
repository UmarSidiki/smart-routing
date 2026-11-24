from __future__ import annotations

import fcntl
import subprocess
from dataclasses import asdict
from pathlib import Path
from typing import Any

from .discovery import build_route_plan, get_default_routes, route_get
from .models import RoutePlan


class RouteApplyError(RuntimeError):
    pass


def _run(cmd: list[str], check: bool = False) -> subprocess.CompletedProcess:
    p = subprocess.run(cmd, capture_output=True, text=True)
    if check and p.returncode != 0:
        raise RouteApplyError(f"{' '.join(cmd)} failed: {p.stderr.strip() or p.stdout.strip()}")
    return p


def clear_managed_defaults(metric: int = 10) -> None:
    for _ in range(32):
        p = _run(["ip", "-4", "route", "show", "default", "metric", str(metric)])
        if p.returncode != 0 or "default" not in p.stdout:
            break
        d = _run(["ip", "-4", "route", "del", "default", "metric", str(metric)])
        if d.returncode != 0:
            break


def clear_proxy_host_route(proxy_ip: str) -> None:
    for _ in range(16):
        p = _run(["ip", "-4", "route", "show", f"{proxy_ip}/32"])
        if p.returncode != 0 or proxy_ip not in p.stdout:
            break
        d = _run(["ip", "-4", "route", "del", f"{proxy_ip}/32"])
        if d.returncode != 0:
            break


def apply_plan(plan: RoutePlan) -> dict:
    lock_path = Path("/run/smart-multipath.lock")
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    with lock_path.open("w") as lockf:
        try:
            fcntl.flock(lockf.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return {"ok": True, "skipped": "lock-held", "plan": plan.to_dict()}

        result = {"ok": True, "changes": [], "warnings": list(plan.warnings), "plan": plan.to_dict()}
        proxy_ip = plan.proxy_ip

        if plan.tun_up and proxy_ip and plan.proxy_underlying:
            clear_proxy_host_route(proxy_ip)
            cmd = ["ip", "-4", "route", "replace", f"{proxy_ip}/32"]
            if plan.proxy_gateway:
                cmd += ["via", plan.proxy_gateway]
            cmd += ["dev", plan.proxy_underlying, "metric", "5"]
            p = _run(cmd)
            if p.returncode != 0:
                result["ok"] = False
                result["warnings"].append(p.stderr.strip() or p.stdout.strip())
            else:
                result["changes"].append(" ".join(cmd))
        elif (not plan.tun_up) and proxy_ip:
            show = _run(["ip", "-4", "route", "show", f"{proxy_ip}/32"])
            if show.returncode == 0 and proxy_ip in show.stdout:
                clear_proxy_host_route(proxy_ip)
                result["changes"].append(f"removed {proxy_ip}/32")

        clear_managed_defaults(plan.metric)

        if len(plan.uplinks) >= 2:
            cmd = ["ip", "-4", "route", "replace", "default", "metric", str(plan.metric)]
            for u in plan.uplinks:
                cmd += u.nexthop_args()
            p = _run(cmd)
            if p.returncode != 0:
                result["ok"] = False
                result["warnings"].append(p.stderr.strip() or p.stdout.strip())
            else:
                result["changes"].append(" ".join(cmd))
        elif len(plan.uplinks) == 1:
            u = plan.uplinks[0]
            cmd = ["ip", "-4", "route", "replace", "default", "metric", str(plan.metric)]
            if u.dev_only or not u.gateway:
                cmd += ["dev", u.name]
            else:
                cmd += ["via", u.gateway, "dev", u.name]
            p = _run(cmd)
            if p.returncode != 0:
                result["ok"] = False
                result["warnings"].append(p.stderr.strip() or p.stdout.strip())
            else:
                result["changes"].append(" ".join(cmd))
        else:
            result["changes"].append("no managed default route installed")

        result["defaults"] = get_default_routes()
        if proxy_ip:
            result["proxy_route"] = route_get(proxy_ip)
        return result


def clear_all(proxy_ip: str | None) -> dict:
    """Remove everything Smart Routing put in the routing table."""
    clear_managed_defaults(10)
    if proxy_ip:
        clear_proxy_host_route(proxy_ip)
    return {"ok": True, "turned_off": True, "changes": ["removed Smart Routing routes"], "defaults": get_default_routes()}


def apply_current(
    config: Any = None,
    weights_path: str = "/etc/smart-multipath.weights",
    disabled_flag: str | None = None,
    dry_run: bool = False,
) -> dict:
    from .config import DEFAULT_CONFIG_FILE, DISABLED_FLAG, Tun2SocksConfig, is_enabled

    if config is None or isinstance(config, (str, Path)):
        cfg = Tun2SocksConfig.load(config or DEFAULT_CONFIG_FILE)
    else:
        cfg = config

    plan = build_route_plan(cfg, weights_path=str(weights_path))
    if dry_run:
        return {"ok": True, "dry_run": True, "plan": plan.to_dict()}
    if not is_enabled(disabled_flag or DISABLED_FLAG):
        return clear_all(plan.proxy_ip or cfg.proxy_ip)
    return apply_plan(plan)
