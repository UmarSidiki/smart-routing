"""Pausing a connection with no internet, and the service that does it."""
import socket
import struct
import threading
from concurrent.futures import Future

import pytest

from smart_routing import daemon, health, netlink, state_file, systemd_nm
from smart_routing.config import Tun2SocksConfig
from smart_routing.models import InterfaceInfo


# ---------- reading targets ----------

def test_targets_accept_addresses_and_skip_junk():
    got = health.parse_targets("1.1.1.1:443, 8.8.8.8:53 ,nope, 1.2.3:80, example.com:443, ::1:443, 9.9.9.9:0, 9.9.9.9:99999")
    assert got == [("1.1.1.1", 443), ("8.8.8.8", 53)]


def test_empty_targets_mean_assume_healthy():
    assert health.probe_connection("eno1", []) is True


def test_any_one_target_answering_is_enough():
    answers = {("1.1.1.1", 443): False, ("8.8.8.8", 443): True}
    def probe(iface, host, port, timeout):
        return answers[(host, port)]

    assert health.probe_connection("eno1", health.parse_targets(health.DEFAULT_TARGETS), probe)
    assert not health.probe_connection("eno1", [("1.1.1.1", 443)], probe)


def test_tcp_probe_reaches_a_local_listener_and_fails_on_a_closed_port(monkeypatch):
    srv = socket.socket()
    srv.bind(("127.0.0.1", 0))
    srv.listen(1)
    port = srv.getsockname()[1]
    threading.Thread(target=lambda: srv.accept(), daemon=True).start()
    # Binding to a device needs a real adapter name; "lo" exists everywhere.
    assert health.tcp_probe("lo", "127.0.0.1", port, timeout=2)
    srv.close()
    assert not health.tcp_probe("lo", "127.0.0.1", port, timeout=1)


def test_probe_over_a_missing_adapter_fails_quietly():
    assert health.tcp_probe("nonexistent9", "127.0.0.1", 9, timeout=1) is False


# ---------- pause and resume rules ----------

def feed(t, name, *results):
    for r in results:
        t.record(name, r)


def test_a_connection_is_paused_after_three_failures_in_a_row():
    t = health.HealthTracker()
    feed(t, "wlan0", False, False)
    assert t.to_pause(["eno1", "wlan0"]) == []
    feed(t, "wlan0", False)
    assert t.to_pause(["eno1", "wlan0"]) == ["wlan0"]


def test_one_good_try_resets_the_failure_count():
    t = health.HealthTracker()
    feed(t, "wlan0", False, False, True, False, False)
    assert t.to_pause(["eno1", "wlan0"]) == []


def test_it_comes_back_after_two_good_tries_not_one():
    t = health.HealthTracker()
    feed(t, "wlan0", False, False, False)
    feed(t, "wlan0", True)
    assert t.to_pause(["eno1", "wlan0"]) == ["wlan0"]
    feed(t, "wlan0", True)
    assert t.to_pause(["eno1", "wlan0"]) == []


def test_a_failure_between_good_tries_keeps_it_paused():
    t = health.HealthTracker()
    feed(t, "wlan0", False, False, False, True, False, True)
    assert t.to_pause(["eno1", "wlan0"]) == ["wlan0"]


def test_the_last_connection_is_never_paused():
    t = health.HealthTracker()
    feed(t, "eno1", False, False, False)
    assert t.to_pause(["eno1"]) == []


def test_if_everything_fails_at_once_nothing_is_paused():
    t = health.HealthTracker()
    for n in ("eno1", "wlan0"):
        feed(t, n, False, False, False)
    assert t.to_pause(["eno1", "wlan0"]) == []


def test_a_connection_that_went_away_is_forgotten():
    t = health.HealthTracker()
    feed(t, "wlan0", False, False, False)
    t.forget_missing(["eno1"])
    feed(t, "wlan0", False)
    assert t.to_pause(["eno1", "wlan0"]) == []  # starts counting from zero again


# ---------- the plan honours pauses, and they expire ----------

def make_plan(monkeypatch, tmp_path, cfg=None, paused=("wlan0",)):
    monkeypatch.setattr(state_file, "STATE_DIR", tmp_path / "run")
    monkeypatch.setattr(state_file, "STATE_PATH", tmp_path / "run" / "state.json")
    if paused is not None:
        state_file.record_health(list(paused))
    from smart_routing import discovery

    ifaces = [
        InterfaceInfo(name="eno1", state="UP", ipv4=["10.0.0.2"], gateway="10.0.0.1", is_candidate=True),
        InterfaceInfo(name="wlan0", state="UP", ipv4=["192.168.1.5"], gateway="192.168.1.1", is_candidate=True),
    ]
    monkeypatch.setattr(discovery, "get_interfaces", lambda: ifaces)
    monkeypatch.setattr(discovery, "load_weights", lambda p: {})
    return discovery.build_route_plan(cfg or Tun2SocksConfig(proxy_mode="off"))


def test_a_paused_connection_is_left_out_with_a_plain_warning(monkeypatch, tmp_path):
    plan = make_plan(monkeypatch, tmp_path)
    assert [u.name for u in plan.uplinks] == ["eno1"]
    assert plan.unhealthy == ["wlan0"]
    assert any("has no internet right now" in w for w in plan.warnings)


def test_pausing_is_ignored_when_the_check_is_turned_off(monkeypatch, tmp_path):
    plan = make_plan(monkeypatch, tmp_path, Tun2SocksConfig(proxy_mode="off", health_check="off"))
    assert [u.name for u in plan.uplinks] == ["eno1", "wlan0"] and plan.unhealthy == []


def test_a_stale_pause_is_ignored_if_the_service_died(monkeypatch, tmp_path):
    make_plan(monkeypatch, tmp_path)
    old = state_file.read()
    old["health"]["checked_at"] -= state_file.HEALTH_MAX_AGE + 5
    state_file.STATE_PATH.write_text(__import__("json").dumps(old))
    assert state_file.paused_connections() == []
    from smart_routing import discovery

    plan = discovery.build_route_plan(Tun2SocksConfig(proxy_mode="off"))
    assert len(plan.uplinks) == 2


def test_the_plan_never_ends_up_with_no_connection(monkeypatch, tmp_path):
    plan = make_plan(monkeypatch, tmp_path, paused=("eno1", "wlan0"))
    assert len(plan.uplinks) == 2 and plan.unhealthy == []


def test_a_single_connection_is_never_paused(monkeypatch, tmp_path):
    from smart_routing import discovery

    make_plan(monkeypatch, tmp_path)
    ifaces = [InterfaceInfo(name="eno1", state="UP", ipv4=["10.0.0.2"], gateway="10.0.0.1", is_candidate=True)]
    monkeypatch.setattr(discovery, "get_interfaces", lambda: ifaces)
    state_file.record_health(["eno1"])
    assert len(discovery.build_route_plan(Tun2SocksConfig(proxy_mode="off")).uplinks) == 1


def test_garbage_in_the_health_record_is_harmless(monkeypatch, tmp_path):
    monkeypatch.setattr(state_file, "STATE_DIR", tmp_path)
    monkeypatch.setattr(state_file, "STATE_PATH", tmp_path / "s.json")
    for bad in ('{"health": 5}', '{"health": {"unhealthy": "x", "checked_at": 1}}',
                '{"health": {"unhealthy": [1, 2], "checked_at": "never"}}'):
        (tmp_path / "s.json").write_text(bad)
        assert state_file.paused_connections() == []


# ---------- settings ----------

def test_health_settings_round_trip_and_validate(tmp_path):
    f = tmp_path / "config.env"
    Tun2SocksConfig(health_check="off", health_targets="9.9.9.9:443").save(f)
    cfg = Tun2SocksConfig.load(f)
    assert cfg.health_check == "off" and cfg.health_targets == "9.9.9.9:443" and cfg.validate() == []


def test_bad_health_settings_are_reported_and_dropped():
    cfg = Tun2SocksConfig(health_check="maybe", health_targets="1.1.1.1:443,evil")
    assert len(cfg.validate()) == 2
    safe, dropped = cfg.sanitized()
    assert dropped == ["HEALTH_CHECK", "HEALTH_TARGETS"]
    assert safe.health_check == "on" and safe.health_targets == "1.1.1.1:443,8.8.8.8:443"


# ---------- reading kernel messages ----------

def msg(typ, body):
    return struct.pack("=IHHII", 16 + len(body), typ, 0, 0, 0) + body + b"\0" * (-len(body) % 4)


def attr(typ, payload):
    return struct.pack("=HH", 4 + len(payload), typ) + payload + b"\0" * (-len(payload) % 4)


def link(name, typ=netlink.RTM_NEWLINK):
    return msg(typ, struct.pack("=BxHiII", 0, 1, 2, 0, 0) + attr(netlink.IFLA_IFNAME, name.encode() + b"\0"))


def addr(index, family=socket.AF_INET, typ=netlink.RTM_NEWADDR):
    return msg(typ, struct.pack("=BBBBI", family, 24, 0, 0, index))


def route(dst_len=0, table=254, priority=None, family=socket.AF_INET, typ=netlink.RTM_NEWROUTE, big_table=None):
    body = struct.pack("=BBBBBBBBI", family, dst_len, 0, 0, table, 0, 0, 0, 0)
    if big_table is not None:
        body += attr(netlink.RTA_TABLE, struct.pack("=I", big_table))
    if priority is not None:
        body += attr(netlink.RTA_PRIORITY, struct.pack("=I", priority))
    return msg(typ, body)


def names_of(events):
    return [(e.kind, e.name) for e in events]


def test_real_connections_and_the_tunnel_are_noticed_but_docker_is_not():
    data = link("wlan0") + link("tun0") + link("docker0") + link("veth12ab") + link("enp3s0", netlink.RTM_DELLINK)
    assert names_of(netlink.parse(data)) == [("link", "wlan0"), ("link", "tun0"), ("link", "enp3s0")]


def test_address_changes_use_the_adapter_name():
    names = {2: "wlan0", 3: "docker0"}
    got = netlink.parse(addr(2) + addr(3) + addr(2, family=socket.AF_INET6), ifname=names.__getitem__)
    assert names_of(got) == [("addr", "wlan0")]


def test_an_address_for_an_adapter_that_vanished_is_skipped():
    def gone(index):
        raise OSError("no such device")

    assert netlink.parse(addr(9), ifname=gone) == []


def test_other_default_routes_matter_but_ours_does_not():
    got = netlink.parse(route(priority=100) + route(priority=10) + route(priority=600, typ=netlink.RTM_DELROUTE))
    assert names_of(got) == [("route", ""), ("route", "")]


def test_only_default_routes_in_the_main_table_matter():
    data = route(dst_len=32, priority=5) + route(dst_len=24) + route(table=100) + route(family=socket.AF_INET6) \
        + route(table=0, big_table=1000)
    assert netlink.parse(data) == []
    assert names_of(netlink.parse(route(table=0, big_table=254))) == [("route", "")]


def test_broken_messages_never_raise():
    good = link("wlan0")
    for data in (b"", b"\x01\x02", good[:10], good[:-3], b"\xff" * 64, good + b"\x00" * 7):
        netlink.parse(data)
    assert names_of(netlink.parse(good + b"junk")) == [("link", "wlan0")]


def test_a_real_socket_can_be_opened():
    sock = netlink.open_socket()
    sock.close()


# ---------- the service, on a fake clock ----------

class Clock:
    def __init__(self):
        self.t = 1000.0

    def __call__(self):
        return self.t


class Inline:
    """Runs jobs immediately, so tests need no threads."""

    def submit(self, fn, *a):
        f = Future()
        try:
            f.set_result(fn(*a))
        except Exception as e:
            f.set_exception(e)
        return f


def plan_result(live, unhealthy=(), tun=False, under="usb0", proxy_ip="192.168.42.1"):
    ups = [{"name": n, "dev_only": False} for n in live]
    paused = list(unhealthy)
    if tun and "tun0" not in paused:
        ups.append({"name": "tun0", "dev_only": True})
    return {"ok": True, "plan": {"uplinks": ups, "unhealthy": paused, "tun_up": tun,
                                 "proxy_underlying": under, "proxy_ip": proxy_ip}}


@pytest.fixture
def svc(monkeypatch, tmp_path):
    monkeypatch.setattr(state_file, "STATE_DIR", tmp_path / "run")
    monkeypatch.setattr(state_file, "STATE_PATH", tmp_path / "run" / "state.json")
    monkeypatch.setattr(daemon, "log_line", lambda m: None)

    class Rig:
        clock = Clock()
        applies = 0
        up = {"eno1": True, "wlan0": True}
        live = ["eno1", "wlan0"]
        cfg = Tun2SocksConfig()

        def apply_fn(self):
            self.applies += 1
            return plan_result([n for n in self.live if n not in state_file.paused_connections()],
                               state_file.paused_connections())

        def probe(self, iface, targets):
            return self.up[iface]

    r = Rig()
    r.d = daemon.Daemon(r.apply_fn, lambda: r.cfg, r.probe, r.clock, Inline())
    return r


def advance(r, seconds, step=1.0):
    end = r.clock.t + seconds
    while r.clock.t < end:
        r.clock.t += step
        r.d.step()


def test_it_applies_once_at_start(svc):
    svc.d.step()
    assert svc.applies == 1 and svc.d.names == ["eno1", "wlan0"]


def test_a_burst_of_changes_causes_one_apply_after_it_settles(svc):
    svc.d.step()
    base = svc.applies
    ev = [netlink.Event("link", "wlan0")]
    for _ in range(5):
        svc.d.on_events(ev)
        svc.clock.t += 0.1
        svc.d.step()
    assert svc.applies == base  # still waiting for it to settle
    advance(svc, 3)
    assert svc.applies == base + 1


def test_no_events_means_no_apply(svc):
    svc.d.step()
    base = svc.applies
    svc.d.on_events([])
    advance(svc, 10)
    assert svc.applies == base


def test_routes_are_never_changed_more_often_than_the_gap(svc):
    svc.d.step()
    times = []
    orig = svc.apply_fn
    svc.d.apply_fn = lambda: (times.append(svc.clock.t), orig())[1]
    for _ in range(10):
        svc.d.on_events([netlink.Event("route", "")])
        svc.clock.t += 0.5
        svc.d.step()
    advance(svc, 10)
    assert all(b - a >= daemon.MIN_APPLY_GAP - 1e-9 for a, b in zip(times, times[1:]))


def test_a_connection_with_no_internet_is_paused_then_restored(svc):
    svc.d.step()
    svc.up["wlan0"] = False
    advance(svc, daemon.FIRST_PROBE_DELAY + 3 * daemon.PROBE_INTERVAL + 5)
    assert state_file.paused_connections() == ["wlan0"]
    assert svc.d.names == ["eno1", "wlan0"]  # still checked, so it can come back
    last = svc.applies
    svc.up["wlan0"] = True
    advance(svc, 3 * daemon.PROBE_INTERVAL + 5)
    assert state_file.paused_connections() == []
    assert svc.applies > last


def test_an_apply_follows_a_change_in_who_is_paused(svc):
    svc.d.step()
    base = svc.applies
    svc.up["wlan0"] = False
    advance(svc, daemon.FIRST_PROBE_DELAY + 3 * daemon.PROBE_INTERVAL + 5)
    assert svc.applies > base


def test_a_healthy_network_causes_no_extra_applies(svc):
    svc.d.step()
    base = svc.applies
    advance(svc, 120)
    assert svc.applies == base and state_file.paused_connections() == []


def test_one_connection_is_never_checked_or_paused(svc):
    svc.live = ["eno1"]
    svc.up["eno1"] = False
    svc.d.step()
    advance(svc, 200)
    assert state_file.paused_connections() == []


def test_everything_down_pauses_nothing(svc):
    svc.d.step()
    svc.up.update({"eno1": False, "wlan0": False})
    advance(svc, 200)
    assert state_file.paused_connections() == []


def tunnel_rig(svc):
    """The phone tunnel is in the shared route, its proxy at 192.168.42.1:1080 over usb0."""
    seen = []
    state = {"proxy_up": True}

    def probe(iface, targets):
        seen.append((iface, tuple(targets)))
        if iface == "usb0":
            assert targets == [("192.168.42.1", 1080)]
            return state["proxy_up"]
        return svc.up[iface]

    svc.d.probe_fn = probe
    svc.d.apply_fn = lambda: plan_result([n for n in ("eno1", "wlan0")], unhealthy=state_file.paused_connections(),
                                         tun=True)
    return seen, state


def test_the_phone_tunnel_is_checked_through_its_proxy_never_through_itself(svc):
    seen, _ = tunnel_rig(svc)
    svc.d.step()
    advance(svc, 60)
    ifaces = {i for i, _t in seen}
    assert "tun0" not in ifaces                       # never over the tunnel
    assert ("usb0", (("192.168.42.1", 1080),)) in seen  # over the cable to the phone's own proxy address
    assert "eno1" in ifaces and "wlan0" in ifaces


def test_a_closed_proxy_app_pauses_the_tunnel_and_it_comes_back(svc):
    seen, state = tunnel_rig(svc)
    svc.d.step()
    state["proxy_up"] = False
    advance(svc, daemon.FIRST_PROBE_DELAY + 3 * daemon.PROBE_INTERVAL + 5)
    assert state_file.paused_connections() == ["tun0"]   # only the tunnel, not the real connections
    state["proxy_up"] = True
    advance(svc, 3 * daemon.PROBE_INTERVAL + 5)           # still probed while paused, so it can return
    assert state_file.paused_connections() == []


def test_the_tunnel_is_not_checked_when_nothing_shares_it(svc):
    seen = []
    svc.d.probe_fn = lambda iface, t: seen.append(iface) or True
    svc.d.apply_fn = lambda: plan_result(["eno1", "wlan0"], tun=False)
    svc.d.step()
    advance(svc, 60)
    assert "usb0" not in seen


def test_the_tunnel_is_not_checked_without_a_known_connection_to_the_phone(svc):
    seen = []
    svc.d.probe_fn = lambda iface, t: seen.append(iface) or True
    svc.d.apply_fn = lambda: plan_result(["eno1", "wlan0"], tun=True, under=None)
    svc.d.step()
    advance(svc, 60)
    assert "tun0" not in seen and "usb0" not in seen


def test_a_bad_proxy_port_never_crashes_the_service(svc):
    svc.cfg = Tun2SocksConfig(proxy_port="not-a-port")
    tunnel_rig(svc)
    svc.d.step()
    advance(svc, 60)


def test_turning_the_check_off_stops_probing_and_clears_pauses(svc):
    svc.d.step()
    svc.up["wlan0"] = False
    advance(svc, daemon.FIRST_PROBE_DELAY + 3 * daemon.PROBE_INTERVAL + 5)
    assert state_file.paused_connections() == ["wlan0"]
    svc.cfg = Tun2SocksConfig(health_check="off")
    advance(svc, 2 * daemon.PROBE_INTERVAL)
    assert state_file.paused_connections() == []


def test_a_failing_apply_does_not_stop_the_service(svc):
    svc.d.apply_fn = lambda: (_ for _ in ()).throw(RuntimeError("ip is missing"))
    svc.d.step()
    svc.d.on_events([netlink.Event("link", "wlan0")])
    advance(svc, 5)  # no exception escapes


def test_a_probe_that_crashes_counts_as_a_failure(svc):
    svc.d.step()
    svc.d.probe_fn = lambda iface, t: (_ for _ in ()).throw(RuntimeError("boom"))
    advance(svc, daemon.FIRST_PROBE_DELAY + 3 * daemon.PROBE_INTERVAL + 5)
    assert state_file.paused_connections() == []  # all failed at once: nothing paused


def test_it_re_applies_now_and_then_in_case_a_route_was_removed(svc):
    svc.d.step()
    base = svc.applies
    advance(svc, daemon.RESYNC_INTERVAL + 5)
    assert svc.applies > base


def test_it_wakes_up_in_time(svc):
    svc.d.step()
    assert 0.05 <= svc.d.next_wakeup(svc.clock()) <= 1.0


def test_the_health_record_stays_fresh_while_nothing_changes(svc, monkeypatch):
    ticks = iter(range(10_000, 20_000))
    monkeypatch.setattr(state_file, "_now", lambda: next(ticks))
    svc.d.step()
    advance(svc, daemon.FIRST_PROBE_DELAY + 2)
    first = state_file.read()["health"]["checked_at"]
    advance(svc, daemon.PROBE_INTERVAL + 2)
    assert state_file.read()["health"]["checked_at"] > first  # refreshed, so the pause cannot expire by accident


# ---------- the real loop, with a socket pair standing in for the kernel ----------

def run_loop_for(svc, sock, seconds=0.6):
    stop = threading.Event()
    svc.d.clock = __import__("time").monotonic
    svc.d.apply_due = None
    svc.d.next_probe = svc.d.next_resync = float("inf")
    t = threading.Thread(target=svc.d.run, args=(stop.is_set, sock), daemon=True)
    t.start()
    return stop, t


def test_the_loop_reacts_to_a_kernel_message_and_stops_when_told(svc, monkeypatch):
    import time

    kernel, ours = socket.socketpair()
    ours.setblocking(False)
    monkeypatch.setattr(daemon, "DEBOUNCE", 0.05)
    stop, t = run_loop_for(svc, ours)
    kernel.send(link("wlan0"))
    deadline = time.time() + 5
    while svc.applies == 0 and time.time() < deadline:
        time.sleep(0.02)
    assert svc.applies == 1
    kernel.send(link("docker0"))  # not a real connection: no apply
    time.sleep(0.3)
    assert svc.applies == 1
    stop.set()
    t.join(5)
    assert not t.is_alive()


def test_missing_kernel_messages_cause_a_fresh_look(svc, monkeypatch):
    import errno
    import time

    class Overflowing:
        def __init__(self):
            self.sent = False
            self.a, self.b = socket.socketpair()

        def fileno(self):
            return self.a.fileno()

        def recv(self, n):
            self.a.recv(1)
            raise OSError(errno.ENOBUFS, "No buffer space available")

    sock = Overflowing()
    monkeypatch.setattr(daemon, "DEBOUNCE", 0.05)
    stop, t = run_loop_for(svc, sock)
    sock.b.send(b"x")
    deadline = time.time() + 5
    while svc.applies == 0 and time.time() < deadline:
        time.sleep(0.02)
    stop.set()
    t.join(5)
    assert svc.applies == 1 and not t.is_alive()


def test_the_loop_tells_systemd_it_is_ready_and_stopping(svc, monkeypatch, tmp_path):
    path = str(tmp_path / "notify")
    srv = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    srv.bind(path)
    srv.settimeout(5)
    monkeypatch.setenv("NOTIFY_SOCKET", path)
    kernel, ours = socket.socketpair()
    stop, t = run_loop_for(svc, ours)
    assert srv.recv(100) == b"READY=1"
    stop.set()
    t.join(5)
    assert srv.recv(100) == b"STOPPING=1"
    srv.close()


# ---------- systemd pieces ----------

def test_sd_notify_does_nothing_without_systemd(monkeypatch):
    monkeypatch.delenv("NOTIFY_SOCKET", raising=False)
    daemon.sd_notify("READY=1")


def test_sd_notify_sends_to_the_socket(monkeypatch, tmp_path):
    path = str(tmp_path / "notify")
    srv = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    srv.bind(path)
    monkeypatch.setenv("NOTIFY_SOCKET", path)
    daemon.sd_notify("READY=1")
    assert srv.recv(100) == b"READY=1"
    srv.close()


def test_watchdog_interval_is_half_of_what_systemd_allows(monkeypatch):
    monkeypatch.setenv("WATCHDOG_USEC", "60000000")
    assert daemon.watchdog_interval() == 30.0
    monkeypatch.setenv("WATCHDOG_USEC", "garbage")
    assert daemon.watchdog_interval() is None
    monkeypatch.delenv("WATCHDOG_USEC")
    assert daemon.watchdog_interval() is None


def test_the_unit_is_locked_down_and_names_its_owner(monkeypatch):
    text = (systemd_nm.RESOURCE_DIR / "smart-routing.service").read_text()
    for needed in ("Type=notify", "WatchdogSec=", "NoNewPrivileges=yes", "ProtectSystem=strict",
                   "ProtectHome=read-only", "CapabilityBoundingSet=", "RestrictAddressFamilies=", "Restart=on-failure"):
        assert needed in text
    assert "example.invalid" not in text
    monkeypatch.setenv("SMART_ROUTING_HOME", "/home/alex")
    rendered = systemd_nm.render_asset(systemd_nm.RESOURCE_DIR / "smart-routing.service").decode()
    assert "Environment=SMART_ROUTING_HOME=/home/alex" in rendered and "@USER_HOME@" not in rendered


def test_the_daemon_command_needs_root(monkeypatch, capsys):
    from smart_routing import cli

    monkeypatch.setattr(cli, "is_root", lambda: False)
    assert cli.main(["daemon"]) == 1
    assert "runs as root" in capsys.readouterr().err


def test_setup_installs_the_unit_and_restarts_the_service():

    assert "daemon_unit" in systemd_nm.ASSETS
    ran = []
    import smart_routing.installer as inst

    orig = inst._run
    inst._run = lambda cmd, check=False: ran.append(cmd) or type("P", (), {"returncode": 0, "stdout": "", "stderr": ""})()
    try:
        inst.apply_system(dry_run=False)
    finally:
        inst._run = orig
    assert ["systemctl", "enable", "smart-routing.service"] in ran
    assert ["systemctl", "restart", "smart-routing.service"] in ran
    assert ran.index(["systemctl", "daemon-reload"]) < ran.index(["systemctl", "restart", "smart-routing.service"])


def test_removal_stops_the_service_before_clearing_routes(tmp_path, monkeypatch):
    from smart_routing import installer
    import smart_routing.routing as routing

    unit = tmp_path / "smart-routing.service"
    unit.write_text("x")
    order = []
    monkeypatch.setattr(installer, "DAEMON_UNIT", unit)
    monkeypatch.setattr(installer, "OWNED_FILES", [unit])
    monkeypatch.setattr(installer, "OWNED_DIRS", [])
    monkeypatch.setattr(installer, "PHONE_HOOK", tmp_path / "none")
    monkeypatch.setattr(installer, "SERVICE", tmp_path / "none2")
    monkeypatch.setattr(installer, "is_root", lambda: True)
    monkeypatch.setattr(installer.program_files, "INSTALL_ROOT", tmp_path / "lib")
    monkeypatch.setattr(installer.program_files, "HELPER_PATH", tmp_path / "libexec" / "helper")
    monkeypatch.setattr(installer, "_run", lambda cmd, check=False: order.append(("run", cmd[:3])) or type("P", (), {"returncode": 0, "stderr": ""})())
    monkeypatch.setattr(routing, "clear_all", lambda ip: order.append(("routes",)) or {"ok": True})
    res = installer.uninstall()
    assert res["ok"]
    stop = order.index(("run", ["systemctl", "disable", "--now"]))
    assert stop < order.index(("routes",))
    names = [r["name"] for r in res["results"]]
    assert names.index("background_service") < names.index("routes")
    assert not unit.exists()


def test_plain_words_exist_for_the_new_steps():
    from smart_routing import plain

    res = {"results": [{"name": "daemon_unit", "status": "installed"}, {"name": "background_service", "status": "stopped"}]}
    text = plain.describe_setup(res)
    assert text.count("Background service") == 2 and "stopped" in text


def test_an_optional_service_that_cannot_start_does_not_fail_setup(monkeypatch):
    from smart_routing import installer, plain

    def fake_run(cmd, check=False):
        bad = cmd[:2] == ["systemctl", "enable"] or cmd[:2] == ["systemctl", "restart"]
        return type("P", (), {"returncode": 1 if bad else 0, "stdout": "", "stderr": "Failed to connect to bus"})()

    monkeypatch.setattr(installer, "_run", fake_run)
    monkeypatch.setattr(installer, "_enable_alerts", lambda dry_run: [])
    results = installer.apply_system(dry_run=False)
    by_name = {r.name: r.status for r in results}
    assert by_name["service_enable"] == "manual" and by_name["service_restart"] == "manual"
    assert by_name["systemctl"] == "ok"  # a real failure elsewhere would still be "failed"
    text = plain.describe_setup({"results": [r.to_dict() for r in results]})
    assert text.startswith("Setup is done, but one thing needs you.")


def test_the_background_service_steps_have_their_own_plain_names():
    from smart_routing import plain

    res = {"dry_run": True, "results": [
        {"name": "systemctl", "status": "would-run"}, {"name": "service_enable", "status": "would-run"},
        {"name": "service_restart", "status": "would-run"}]}
    text = plain.describe_setup(res)
    assert "Reload system services" in text and "Turn on the background service" in text and "Start the background service" in text
