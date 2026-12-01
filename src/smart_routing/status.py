from __future__ import annotations

import subprocess
from pathlib import Path
from typing import Any

from . import ipv6 as ipv6_mod
from . import program_files
from . import state_file
from .config import DEFAULT_CONFIG_FILE, DEFAULT_WEIGHTS_FILE, Tun2SocksConfig, is_enabled
from .discovery import build_route_plan, get_default_routes, route_get


def get_status_data(
    config_file: str | Path | None = None,
    weights_file: str | Path | None = None,
) -> dict[str, Any]:
    """Collect system status, route plan, and tunnel health without mutating state."""
    cfg = Tun2SocksConfig.load(config_file or DEFAULT_CONFIG_FILE)
    plan = build_route_plan(cfg, weights_file or DEFAULT_WEIGHTS_FILE)
    try:
        p = subprocess.run(
            ["systemctl", "is-active", "tun2socks.service"],
            capture_output=True,
            text=True,
            timeout=5.0,
        )
        tun_active = p.stdout.strip()
    except Exception:
        tun_active = ""

    plan_dict = plan.to_dict()
    saved = state_file.read()
    return {
        "tun2socks": tun_active,
        "config": cfg.__dict__,
        "plan": plan_dict,
        "default_routes": get_default_routes(),
        "proxy_route": route_get(plan.proxy_ip) if plan.proxy_ip else "",
        "proxy_mode": cfg.proxy_mode,
        "enabled": is_enabled(),
        "ipv6_risk": ipv6_mod.check(plan_dict),
        # managed, missing, outdated or current. See program_files.py.
        "program_files": program_files.state(),
        # What the phone hook and the last routing run recorded. Empty after a restart.
        "last_event": saved.get("last_event"),
        "applied_at": saved.get("applied_at"),
    }
