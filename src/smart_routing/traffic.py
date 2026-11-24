"""Live traffic per connection, read from the kernel's byte counters.

Cheap enough to read every second: it only opens two small files per adapter.
"""
from __future__ import annotations

from pathlib import Path

SYS_NET = Path("/sys/class/net")


def read_counters(names: list[str], base: Path = SYS_NET) -> dict[str, tuple[int, int]]:
    """Return {name: (received_bytes, sent_bytes)} for adapters that exist."""
    out: dict[str, tuple[int, int]] = {}
    for n in names:
        stats = base / n / "statistics"
        try:
            rx = int((stats / "rx_bytes").read_text().strip())
            tx = int((stats / "tx_bytes").read_text().strip())
        except (OSError, ValueError):
            continue
        out[n] = (rx, tx)
    return out


def rates(prev: dict[str, tuple[int, int]], cur: dict[str, tuple[int, int]], seconds: float) -> dict[str, tuple[float, float]]:
    """Bytes per second down and up, per adapter, between two readings.

    A counter that went backwards (adapter replugged) counts as 0.
    """
    seconds = max(seconds, 0.001)
    out = {}
    for n, (rx, tx) in cur.items():
        if n not in prev:
            continue
        prx, ptx = prev[n]
        out[n] = (max(rx - prx, 0) / seconds, max(tx - ptx, 0) / seconds)
    return out


def human_rate(bytes_per_second: float) -> str:
    """Show a rate the way a speed test does: bits per second."""
    bits = bytes_per_second * 8
    if bits < 1_000:
        return "0"
    if bits < 1_000_000:
        return f"{bits / 1_000:.0f} kbps"
    return f"{bits / 1_000_000:.1f} Mbps"


def human_bytes(n: float) -> str:
    for unit in ("B", "KB", "MB", "GB"):
        if n < 1000 or unit == "GB":
            return f"{n:.0f} {unit}" if unit == "B" else f"{n:.1f} {unit}"
        n /= 1000
    return f"{n:.1f} TB"
