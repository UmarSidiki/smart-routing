"""Turning speed test results into shares (weights)."""
from __future__ import annotations

MAX_SHARE = 5


def from_speeds(results: dict[str, dict], max_share: int = MAX_SHARE) -> dict[str, int]:
    """Give each tested connection a share in proportion to its speed.

    The fastest gets `max_share`, the others scale down, never below 1.
    Connections that failed the test are left out, so their share is unchanged.
    """
    speeds = {n: r.get("mbps", 0.0) for n, r in results.items() if r.get("ok") and r.get("mbps", 0) > 0}
    if not speeds:
        return {}
    top = max(speeds.values())
    return {n: max(1, min(max_share, round(s / top * max_share))) for n, s in speeds.items()}


def parse_assignments(items: list[str]) -> dict[str, int]:
    """Read NAME=NUMBER pairs from the command line. Raises ValueError on bad input."""
    from .config import IFACE_RE

    out: dict[str, int] = {}
    for it in items:
        name, sep, value = it.partition("=")
        if not sep or not IFACE_RE.match(name) or not value.isdigit():
            raise ValueError(f"Use NAME=NUMBER, for example eno1=3 (got {it!r})")
        n = int(value)
        if n > 20:
            raise ValueError(f"Share for {name} is too large (most is 20)")
        out[name] = n
    return out
