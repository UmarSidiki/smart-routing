from __future__ import annotations

import fcntl
import os
import subprocess
from pathlib import Path
from typing import Any, Callable

from . import state_file
from .discovery import build_route_plan, get_default_routes, route_get
from .models import RoutePlan

LOCK_PATH = Path("/run/smart-multipath.lock")
# Touched by anyone who wants a routing run. The run that holds the lock looks
# for it when it finishes, and goes around once more.
DIRTY_PATH = Path("/run/smart-multipath.dirty")
MAX_ROUNDS = 5
LOG_TAG = "smart-multipath"  # `smart-routing logs` reads this tag


class RouteApplyError(RuntimeError):
    pass


def _run(cmd: list[str], check: bool = False, timeout: float = 10.0) -> subprocess.CompletedProcess:
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        p = subprocess.CompletedProcess(cmd, 124, "", f"{' '.join(cmd)} timed out")
    if check and p.returncode != 0:
        raise RouteApplyError(f"{' '.join(cmd)} failed: {p.stderr.strip() or p.stdout.strip()}")
    return p


def log_line(message: str) -> None:
    """Write one line to the system journal. Only when running as root. Never raises."""
    if os.geteuid() != 0:
        return
    try:
        subprocess.run(["logger", "-t", LOG_TAG, "--", message], capture_output=True, timeout=5)
    except Exception:
        pass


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
    """Make the routing table match the plan. The caller holds the lock."""
    result = {"ok": True, "changes": [], "warnings": list(plan.warnings), "plan": plan.to_dict()}
    proxy_ip = plan.proxy_ip

    if plan.tun_up and proxy_ip and plan.proxy_underlying:
        # `replace` swaps the route in one step. Deleting first would leave
        # a gap where proxy traffic could loop through the tunnel.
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

    # No clearing first: `ip route replace` swaps our route in one step, so
    # a failed replace leaves the previous working route in place.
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
        clear_managed_defaults(plan.metric)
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


def run_coalesced(once: Callable[[], dict]) -> dict:
    """Run `once` under the lock. Callers that arrive meanwhile are not lost.

    Network events often arrive in bursts. A caller that finds the lock taken
    cannot just give up: the run in progress may already have looked at the
    network. So every caller first marks "work pending", then tries the lock.
    The holder checks the mark after it unlocks and goes around again.
    Marking before locking closes the gap where an event could slip between
    the holder's last check and its unlock.
    """
    ran: dict | None = None
    try:
        DIRTY_PATH.parent.mkdir(parents=True, exist_ok=True)
        DIRTY_PATH.touch()
    except OSError:
        pass
    for _ in range(MAX_ROUNDS):
        with LOCK_PATH.open("w") as lockf:
            try:
                fcntl.flock(lockf.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                # The holder will see the mark and run again for us.
                return ran if ran is not None else {"ok": True, "skipped": "lock-held"}
            DIRTY_PATH.unlink(missing_ok=True)
            ran = once()
        if not DIRTY_PATH.exists():
            return ran
    return ran if ran is not None else {"ok": True, "skipped": "lock-held"}


def apply_current(
    config: Any = None,
    weights_path: str = "/etc/smart-multipath.weights",
    disabled_flag: str | None = None,
    dry_run: bool = False,
) -> dict:
    from .config import DEFAULT_CONFIG_FILE, DISABLED_FLAG, Tun2SocksConfig, is_enabled

    def load():
        if config is None or isinstance(config, (str, Path)):
            return Tun2SocksConfig.load(config or DEFAULT_CONFIG_FILE)
        return config

    if dry_run:
        plan = build_route_plan(load(), weights_path=str(weights_path))
        return {"ok": True, "dry_run": True, "plan": plan.to_dict()}

    def once() -> dict:
        # Look at the network fresh on every round.
        cfg = load()
        dropped: list[str] = []
        if hasattr(cfg, "sanitized"):
            cfg, dropped = cfg.sanitized()
        if dropped:
            log_line("Ignored bad values in the proxy settings: " + ", ".join(dropped))
        plan = build_route_plan(cfg, weights_path=str(weights_path))
        if not is_enabled(disabled_flag or DISABLED_FLAG):
            res = clear_all(plan.proxy_ip or cfg.proxy_ip)
            log_line("Smart Routing is turned off; normal internet is in use")
        else:
            res = apply_plan(plan)
            for action in plan.actions:
                log_line(action)
            for warning in res.get("warnings", []):
                log_line(f"WARNING: {warning}")
        state_file.record_apply(res)
        return res

    return run_coalesced(once)
