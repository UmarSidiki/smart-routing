"""Is a connection really carrying internet?

A connection can be "up" and still have no internet: a Wi-Fi that lost its
uplink, a hotspot that ran out of data. The kernel keeps sending a share of
new connections down it, and they go nowhere.

Every few seconds the service tries a plain TCP connection to a couple of
well-known addresses, over each connection on its own. No data is sent.
A connection that fails several times in a row is paused. It comes back after
a few good tries. Two safeguards keep this from doing harm:

- The last connection is never paused.
- If every connection fails at once, the check itself is probably the problem
  (or the whole internet is down), so nothing is paused.
"""
from __future__ import annotations

import socket
from typing import Callable

from .config import is_ipv4

FAIL_LIMIT = 3  # failed tries in a row before a connection is paused
OK_LIMIT = 2    # good tries in a row before it comes back
PROBE_TIMEOUT = 3.0
DEFAULT_TARGETS = "1.1.1.1:443,8.8.8.8:443"


def parse_targets(text: str) -> list[tuple[str, int]]:
    """Read "1.1.1.1:443,8.8.8.8:443". Bad entries are skipped. Addresses only, no names,
    so a DNS problem is never mistaken for a connection problem."""
    out: list[tuple[str, int]] = []
    for part in (text or "").split(","):
        host, sep, port = part.strip().rpartition(":")
        if not sep or not port.isdigit() or not (1 <= int(port) <= 65535):
            continue
        if not is_ipv4(host):
            continue
        out.append((host, int(port)))
    return out


def tcp_probe(iface: str, host: str, port: int, timeout: float = PROBE_TIMEOUT) -> bool:
    """Can we open a TCP connection to host:port over this one connection?"""
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        sock.settimeout(timeout)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, iface.encode())
        sock.connect((host, port))
        return True
    except OSError:
        return False
    finally:
        sock.close()


def probe_connection(
    iface: str,
    targets: list[tuple[str, int]],
    probe: Callable[[str, str, int, float], bool] = tcp_probe,
    timeout: float = PROBE_TIMEOUT,
) -> bool:
    """Healthy when any one target answers. With no targets, assume healthy."""
    if not targets:
        return True
    return any(probe(iface, host, port, timeout) for host, port in targets)


class HealthTracker:
    """Remembers recent results and applies the pause and resume rules."""

    def __init__(self, fail_limit: int = FAIL_LIMIT, ok_limit: int = OK_LIMIT):
        self.fail_limit = fail_limit
        self.ok_limit = ok_limit
        self._fails: dict[str, int] = {}
        self._oks: dict[str, int] = {}
        self._paused: set[str] = set()

    def record(self, name: str, ok: bool) -> None:
        if ok:
            self._fails[name] = 0
            self._oks[name] = self._oks.get(name, 0) + 1
            if name in self._paused and self._oks[name] >= self.ok_limit:
                self._paused.discard(name)
        else:
            self._oks[name] = 0
            self._fails[name] = self._fails.get(name, 0) + 1
            if self._fails[name] >= self.fail_limit:
                self._paused.add(name)

    def forget_missing(self, names: list[str]) -> None:
        """A connection that is gone is not paused any more."""
        keep = set(names)
        for d in (self._fails, self._oks):
            for n in [n for n in d if n not in keep]:
                del d[n]
        self._paused &= keep

    def to_pause(self, names: list[str]) -> list[str]:
        """Which of `names` to leave out of sharing right now, in the order given."""
        paused = [n for n in names if n in self._paused]
        # Never pause the last connection, and never pause everything at once.
        if len(names) < 2 or len(paused) >= len(names):
            return []
        return paused
