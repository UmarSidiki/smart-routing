"""The background service: keep routes right, and pause a connection with no internet.

It does two jobs.

1. Wake up when the kernel reports a network change, wait a moment for the
   changes to settle, then run `apply`. This replaces waiting for
   NetworkManager, so it works with any network manager.
2. Every few seconds, check that each connection really reaches the internet
   (see health.py). Pause one that does not. Bring it back when it does.

It is optional. Without it, the NetworkManager hooks still keep routes right.
If it stops, the routes it made stay in place ("fails static"), and systemd
restarts it. A pause expires on its own if the service dies (state_file.py).
"""
from __future__ import annotations

import errno
import os
import select
import signal
import socket
import time
from concurrent.futures import Executor, Future, ThreadPoolExecutor
from typing import Any, Callable

from . import health, netlink, state_file
from .routing import log_line

DEBOUNCE = 1.0          # wait for a burst of changes to settle
MIN_APPLY_GAP = 2.0     # never change routes more often than this
PROBE_INTERVAL = 15.0   # seconds between health checks
FIRST_PROBE_DELAY = 5.0 # after start, give new connections a moment
RESYNC_INTERVAL = 300.0 # re-apply now and then, in case someone removed our route


def sd_notify(message: str) -> None:
    """Tell systemd we are ready or alive. Does nothing outside systemd."""
    addr = os.environ.get("NOTIFY_SOCKET")
    if not addr:
        return
    if addr.startswith("@"):
        addr = "\0" + addr[1:]
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as s:
            s.connect(addr)
            s.sendall(message.encode())
    except OSError:
        pass


def watchdog_interval() -> float | None:
    """Half the time systemd allows between signs of life, or None when off."""
    try:
        usec = int(os.environ.get("WATCHDOG_USEC", "0"))
    except ValueError:
        return None
    return usec / 2_000_000 if usec > 0 else None


class Daemon:
    def __init__(
        self,
        apply_fn: Callable[[], dict],
        load_config: Callable[[], Any],
        probe_fn: Callable[[str, list[tuple[str, int]]], bool] = lambda iface, targets: health.probe_connection(iface, targets),
        clock: Callable[[], float] = time.monotonic,
        executor: Executor | None = None,
    ):
        self.apply_fn = apply_fn
        self.load_config = load_config
        self.probe_fn = probe_fn
        self.clock = clock
        self.executor = executor or ThreadPoolExecutor(max_workers=8)
        self.tracker = health.HealthTracker()
        self.names: list[str] = []        # connections to check
        # The phone tunnel, when there is one: how to tell if its proxy still answers.
        self.tun: dict[str, Any] | None = None
        self.published: list[str] = []    # connections currently paused
        now = clock()
        self.apply_due: float | None = now  # apply once at start
        self.next_probe = now + FIRST_PROBE_DELAY
        self.next_resync = now + RESYNC_INTERVAL
        self.last_apply = float("-inf")
        self._round: dict[str, Future] = {}  # probes in flight, by connection

    # ---- inputs ----

    def on_events(self, events: list[netlink.Event]) -> None:
        """A network change. Run apply soon, after the burst settles."""
        if events and self.apply_due is None:
            self.apply_due = self.clock() + DEBOUNCE

    # ---- one pass of the loop ----

    def step(self, now: float | None = None) -> None:
        now = self.clock() if now is None else now
        self._collect_probes(now)
        if self.apply_due is not None and now >= self.apply_due:
            if now - self.last_apply < MIN_APPLY_GAP:
                self.apply_due = self.last_apply + MIN_APPLY_GAP
            else:
                self._apply(now)
        if not self._round and now >= self.next_probe:
            self._start_probes(now)
        if now >= self.next_resync:
            self.next_resync = now + RESYNC_INTERVAL
            if self.apply_due is None:
                self.apply_due = now

    def next_wakeup(self, now: float) -> float:
        """Seconds until something needs doing, at most one."""
        due = [self.next_probe, self.next_resync]
        if self.apply_due is not None:
            due.append(self.apply_due)
        if self._round:
            due.append(now + 0.2)  # poll a running probe round
        return max(0.05, min(1.0, min(due) - now))

    # ---- apply ----

    def _apply(self, now: float) -> None:
        self.apply_due = None
        self.last_apply = now
        try:
            res = self.apply_fn()
        except Exception as e:  # keep running whatever happens
            log_line(f"WARNING: routing run failed: {e}")
            return
        plan = res.get("plan") or {}
        # Check paused connections too, so they can come back.
        live = [u["name"] for u in plan.get("uplinks", []) if not u.get("dev_only")]
        self.names = live + [n for n in plan.get("unhealthy", []) if n not in live]
        self.tun = self._tunnel_check(plan, self._cfg())
        if self.tun and self.tun["name"] not in self.names:
            self.names.append(self.tun["name"])

    def _cfg(self):
        """The current settings, or None if they cannot be read. Read once per use."""
        try:
            return self.load_config()
        except Exception:
            return None

    def _tunnel_check(self, plan: dict, cfg) -> dict[str, Any] | None:
        """The proxy tunnel has no route of its own to test through. Ask its proxy instead.

        The test goes over the real connection that reaches the proxy (a Wi-Fi or a
        USB cable), never through the tunnel. So it still works while the tunnel is
        paused, and the tunnel can come back. If the proxy is not running,
        the tunnel would swallow a share of traffic, so it is paused.
        """
        shared = {u["name"] for u in plan.get("uplinks", []) if u.get("dev_only")} | set(plan.get("unhealthy", []))
        under, ip = plan.get("proxy_underlying"), plan.get("proxy_ip")
        if cfg is None or not (plan.get("tun_up") and under and ip):
            return None
        try:
            port = int(cfg.proxy_port or 1080)
        except ValueError:
            return None
        tun_name = cfg.tun_interface or "tun0"
        if tun_name not in shared or not 1 <= port <= 65535:
            return None
        return {"name": tun_name, "iface": under, "target": (ip, port)}

    # ---- health ----

    def _start_probes(self, now: float) -> None:
        self.next_probe = now + PROBE_INTERVAL
        cfg = self._cfg()
        enabled = cfg is None or cfg.health_check != "off"
        names = list(self.names)
        if not enabled or len(names) < 2:
            if enabled:
                self.tracker.forget_missing(names)
            if self.published:
                self._publish([], now)
            return
        targets = health.parse_targets(cfg.health_targets if cfg else health.DEFAULT_TARGETS)
        self.tracker.forget_missing(names)
        # One job per connection, so a slow one does not hold up the rest.
        self._round = {n: self._submit_probe(n, targets) for n in names}

    def _submit_probe(self, name: str, targets: list[tuple[str, int]]) -> Future:
        if self.tun and name == self.tun["name"]:
            return self.executor.submit(self.probe_fn, self.tun["iface"], [self.tun["target"]])
        return self.executor.submit(self.probe_fn, name, targets)

    def _collect_probes(self, now: float) -> None:
        if not self._round or not all(f.done() for f in self._round.values()):
            return
        round_, self._round = self._round, {}
        names = list(round_)
        for name, fut in round_.items():
            try:
                ok = bool(fut.result())
            except Exception:
                ok = False
            self.tracker.record(name, ok)
        self._publish(self.tracker.to_pause(names), now)

    def _publish(self, paused: list[str], now: float) -> None:
        changed = sorted(paused) != sorted(self.published)
        self.published = list(paused)
        state_file.record_health(paused)  # also refreshes the timestamp
        if changed:
            log_line("Connections paused for having no internet: " + (", ".join(paused) or "none"))
            self.apply_due = now  # apply now; MIN_APPLY_GAP still holds

    # ---- the real loop ----

    def run(self, stop: Callable[[], bool], sock: socket.socket) -> None:
        sd_notify("READY=1")
        wd = watchdog_interval()
        next_wd = self.clock()
        while not stop():
            now = self.clock()
            timeout = self.next_wakeup(now)
            if wd:
                timeout = max(0.05, min(timeout, next_wd - now))
            try:
                ready, _, _ = select.select([sock], [], [], timeout)
            except InterruptedError:
                ready = []
            if ready:
                try:
                    self.on_events(netlink.parse(sock.recv(65535)))
                except OSError as e:
                    if e.errno == errno.ENOBUFS:
                        # We missed messages. Look again from scratch.
                        self.on_events([netlink.Event("route", "")])
                    elif e.errno not in (errno.EAGAIN, errno.EINTR):
                        raise
            self.step()
            if wd and self.clock() >= next_wd:
                sd_notify("WATCHDOG=1")
                next_wd = self.clock() + wd
        sd_notify("STOPPING=1")


def run_forever(config_path: str, weights_path: str) -> int:
    """Entry point for `smart-routing daemon`. Runs until stopped."""
    from .config import Tun2SocksConfig
    from .routing import apply_current

    def load():
        return Tun2SocksConfig.load(config_path).sanitized()[0]

    daemon = Daemon(
        apply_fn=lambda: apply_current(config_path, weights_path),
        load_config=load,
    )
    stopping = {"now": False}

    def stop(*_a):
        stopping["now"] = True

    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    sock = netlink.open_socket()
    try:
        daemon.run(lambda: stopping["now"], sock)
    finally:
        sock.close()
        daemon.executor.shutdown(wait=False, cancel_futures=True)
    return 0
