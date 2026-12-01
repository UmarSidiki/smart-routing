from __future__ import annotations

from dataclasses import dataclass, field, asdict
from typing import Any


@dataclass
class InterfaceInfo:
    name: str
    state: str = "UNKNOWN"
    ipv4: list[str] = field(default_factory=list)
    gateway: str | None = None
    is_candidate: bool = False
    is_tun: bool = False
    role: str = ""
    weight: int = 1


@dataclass
class Uplink:
    name: str
    gateway: str | None
    weight: int = 1
    dev_only: bool = False  # tun0 has no gateway

    def nexthop_args(self) -> list[str]:
        args = ["nexthop"]
        if self.gateway and not self.dev_only:
            args += ["via", self.gateway]
        args += ["dev", self.name, "weight", str(max(1, int(self.weight)))]
        return args


@dataclass
class RoutePlan:
    metric: int = 10
    proxy_ip: str | None = None
    proxy_underlying: str | None = None
    proxy_gateway: str | None = None
    tun_up: bool = False
    uplinks: list[Uplink] = field(default_factory=list)
    proxy_mode: str = "auto"
    switched_off: list[str] = field(default_factory=list)
    unhealthy: list[str] = field(default_factory=list)  # paused: no internet right now
    warnings: list[str] = field(default_factory=list)
    actions: list[str] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        d = asdict(self)
        d["uplinks"] = [asdict(u) for u in self.uplinks]
        return d
