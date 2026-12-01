"""Real kernel tests, inside a private network namespace.

Everything else in the test suite fakes `ip`. These tests run the real commands,
the real route table and the real kernel messages. Each test gets its own
throwaway network (`unshare -Urn`, no root needed), so the computer running the
tests is never touched.

Topology, per test: two "ISPs" (eth0 and eth1, each with its own default route)
joined to peer ends in the same namespace.
"""
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import textwrap
from pathlib import Path

import pytest

SRC = str(Path(__file__).resolve().parent.parent / "src")


def _can_use_namespaces() -> bool:
    if not (shutil.which("unshare") and shutil.which("ip")):
        return False
    try:
        return subprocess.run(["unshare", "-Urn", "ip", "link"], capture_output=True, timeout=10).returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


# CI sets REQUIRE_NETNS=1 so these tests can never be skipped there without anyone noticing.
REQUIRED = os.environ.get("REQUIRE_NETNS") == "1"
pytestmark = pytest.mark.skipif(not (REQUIRED or _can_use_namespaces()), reason="needs unprivileged network namespaces")

PRELUDE = textwrap.dedent('''
    import os, subprocess, sys, time, tempfile, socket, json
    from pathlib import Path

    def sh(cmd):
        return subprocess.run(cmd, shell=True, check=True, capture_output=True, text=True).stdout

    def ip(args):
        return sh("ip -4 " + args)

    NAMES = __NAMES__
    NETS = __NETS__
    sh("ip link set lo up")
    # What Setup configures (loose reverse-path filtering). Stated here so a test's outcome never
    # depends on whatever the machine running it happens to have set.
    for key in ("all", "default"):
        subprocess.run(["sysctl", "-q", "-w", f"net.ipv4.conf.{key}.rp_filter=2"], capture_output=True)
    for n, (name, net, metric) in enumerate(zip(NAMES, NETS, (100, 200))):
        sh(f"ip link add {name} type veth peer name peer{n}")
        sh(f"ip addr add {net}.2/24 dev {name}")
        sh(f"ip addr add {net}.1/24 dev peer{n}")
        sh(f"ip link set {name} up && ip link set peer{n} up")
        sh(f"ip route add default via {net}.1 dev {name} metric {metric}")

    from smart_routing import routing, discovery, state_file, health, netlink
    from smart_routing.config import Tun2SocksConfig
    from smart_routing.models import RoutePlan, Uplink

    tmp = Path(tempfile.mkdtemp())
    state_file.STATE_DIR = tmp / "run"
    state_file.STATE_PATH = tmp / "run" / "state.json"
    routing.LOCK_PATH = tmp / "lock"
    routing.DIRTY_PATH = tmp / "dirty"
    # Inside the namespace we look like root, but the system journal is shared with the real
    # computer. Never write test lines there: they would show up as real activity.
    routing.log_line = lambda message: None
    from smart_routing import daemon
    daemon.log_line = lambda message: None   # the service imported its own copy of the name
    CFG = Tun2SocksConfig(proxy_mode="off")

    def plan():
        return discovery.build_route_plan(CFG, weights_path=str(tmp / "no-weights"))

    def managed():
        return ip("route show default metric 10").strip()
''')


def in_namespace(body: str, timeout: int = 60, names=("eth0", "eth1"), nets=("10.0.1", "10.0.2")) -> str:
    """Run `body` inside a fresh private network and return what it printed.

    `names` and `nets` are the two connections' adapter names and address ranges.
    """
    prelude = PRELUDE.replace("__NAMES__", repr(tuple(names))).replace("__NETS__", repr(tuple(nets)))
    # Output goes to files, not pipes. A helper the test starts (a server, the far namespace) can outlive
    # the script after a failed assertion, and it would keep a pipe open and make us wait the whole timeout
    # for output that never ends. Its own process group lets us stop those helpers when the script is done.
    with tempfile.TemporaryFile("w+") as out, tempfile.TemporaryFile("w+") as err:
        proc = subprocess.Popen(
            ["unshare", "-Urn", sys.executable, "-c", prelude + textwrap.dedent(body)],
            stdout=out, stderr=err, text=True, start_new_session=True,
            env={"PATH": os.environ["PATH"], "PYTHONPATH": SRC, "HOME": os.environ.get("HOME", "/tmp")},
        )
        timed_out = False
        try:
            proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
        finally:
            try:
                os.killpg(proc.pid, signal.SIGKILL)   # the script's helpers, whatever happened
            except ProcessLookupError:
                pass
            proc.wait()
        out.seek(0)
        err.seek(0)
        stdout, stderr = out.read(), err.read()
    if timed_out:
        raise AssertionError(f"timed out after {timeout}s inside the namespace:\n{stdout}\n{stderr}")
    p = subprocess.CompletedProcess(proc.args, proc.returncode, stdout, stderr)
    assert p.returncode == 0, f"inside the namespace:\n{p.stdout}\n{p.stderr}"
    return p.stdout


# ---------- discovery and applying, for real ----------

def test_both_connections_are_found_with_their_own_gateways():
    in_namespace('''
        p = plan()
        got = {u.name: u.gateway for u in p.uplinks}
        assert got == {"eth0": "10.0.1.1", "eth1": "10.0.2.1"}, got
    ''')


def test_a_multipath_route_is_really_installed():
    in_namespace('''
        res = routing.apply_plan(plan())
        assert res["ok"], res
        r = managed()
        assert r.count("nexthop") == 2, r
        assert "via 10.0.1.1 dev eth0 weight 1" in r and "via 10.0.2.1 dev eth1 weight 1" in r, r
        # the connections' own routes are untouched
        assert "metric 100" in ip("route show default") and "metric 200" in ip("route show default")
    ''')


def test_weights_become_real_nexthop_weights():
    in_namespace('''
        p = plan()
        p.uplinks[0].weight = 3
        assert routing.apply_plan(p)["ok"]
        assert "weight 3" in managed()
    ''')


def test_applying_twice_changes_nothing():
    in_namespace('''
        routing.apply_plan(plan())
        first = managed()
        assert routing.apply_plan(plan())["ok"]
        assert managed() == first and ip("route show default metric 10").count("nexthop") == 2
    ''')


def test_losing_a_connection_swaps_to_a_single_route_with_no_leftovers():
    in_namespace('''
        routing.apply_plan(plan())
        sh("ip link set eth1 down")
        p = plan()
        assert [u.name for u in p.uplinks] == ["eth0"], p.uplinks
        assert routing.apply_plan(p)["ok"]
        r = managed()
        assert "eth1" not in r and "nexthop" not in r and "dev eth0" in r, r
        assert r.count("default") == 1, r
    ''')


def test_a_connection_coming_back_rejoins_the_route():
    in_namespace('''
        sh("ip link set eth1 down")
        routing.apply_plan(plan())
        sh("ip link set eth1 up")
        sh("ip route add default via 10.0.2.1 dev eth1 metric 200")  # what a network manager does
        assert routing.apply_plan(plan())["ok"]
        assert managed().count("nexthop") == 2, managed()
    ''')


def test_a_failed_change_keeps_the_route_that_was_working():
    """The old code deleted first. A failed add then left no route at all."""
    in_namespace('''
        routing.apply_plan(plan())
        before = managed()
        assert before.count("nexthop") == 2
        bad = RoutePlan(uplinks=[Uplink("eth0", "10.0.1.1"), Uplink("nonexistent9", "10.0.9.1")])
        res = routing.apply_plan(bad)
        assert not res["ok"] and res["warnings"], res
        assert managed() == before, (managed(), before)  # still there, still working
    ''')


def test_the_internet_keeps_working_while_the_route_is_replaced():
    in_namespace('''
        routing.apply_plan(plan())
        for _ in range(20):
            routing.apply_plan(plan())
            assert "eth" in ip("route get 8.8.8.8")  # there is always an answer
    ''')


def test_no_connections_removes_only_our_route():
    in_namespace('''
        routing.apply_plan(plan())
        sh("ip link set eth0 down && ip link set eth1 down")
        p = plan()
        assert p.uplinks == []
        assert routing.apply_plan(p)["ok"]
        assert managed() == ""
    ''')


def test_turning_off_removes_our_route_and_leaves_the_others():
    in_namespace('''
        routing.apply_plan(plan())
        routing.clear_all(None)
        assert managed() == ""
        d = ip("route show default")
        assert "metric 100" in d and "metric 200" in d, d
    ''')


def test_the_phone_route_is_replaced_in_place_never_gapped():
    in_namespace('''
        p = RoutePlan(proxy_ip="10.0.1.77", tun_up=True, proxy_underlying="eth0", proxy_gateway="10.0.1.1",
                      uplinks=[Uplink("eth1", "10.0.2.1")])
        assert routing.apply_plan(p)["ok"]
        assert "10.0.1.77 via 10.0.1.1 dev eth0 metric 5" in ip("route show 10.0.1.77/32")
        p.proxy_gateway = None  # the same destination, changed
        assert routing.apply_plan(p)["ok"]
        r = ip("route show 10.0.1.77/32")
        assert r.count("10.0.1.77") == 1 and "metric 5" in r, r
    ''')


def test_a_paused_connection_really_leaves_the_route_and_returns():
    in_namespace('''
        state_file.record_health(["eth1"])
        assert [u.name for u in plan().uplinks] == ["eth0"]
        assert routing.apply_plan(plan())["ok"] and "eth1" not in managed()
        state_file.record_health([])
        assert routing.apply_plan(plan())["ok"] and managed().count("nexthop") == 2
    ''')


def test_apply_current_end_to_end_records_state_and_pauses():
    in_namespace('''
        cfg = tmp / "config.env"
        cfg.write_text('PROXY_MODE="off"\\n')
        flag = str(tmp / "no-disabled-flag")
        res = routing.apply_current(str(cfg), weights_path=str(tmp / "w"), disabled_flag=flag)
        assert res["ok"] and managed().count("nexthop") == 2
        saved = state_file.read()
        assert saved["apply"]["ok"] and saved["applied_at"] > 0
        # a burst of callers: everyone returns, the route stays right
        for _ in range(5):
            routing.apply_current(str(cfg), weights_path=str(tmp / "w"), disabled_flag=flag)
        assert managed().count("nexthop") == 2
    ''')


# ---------- the real kernel's messages ----------

def test_the_parser_understands_what_the_real_kernel_sends():
    in_namespace('''
        sock = netlink.open_socket()

        def drain():
            time.sleep(0.2)
            events = []
            while True:
                try:
                    events += netlink.parse(sock.recv(65535))
                except BlockingIOError:
                    return events

        drain()
        sh("ip link set eth1 down")
        got = {(e.kind, e.name) for e in drain()}
        assert ("link", "eth1") in got, got

        sh("ip link set eth1 up")
        drain()
        sh("ip addr add 10.0.3.5/24 dev eth0")
        got = {(e.kind, e.name) for e in drain()}
        assert ("addr", "eth0") in got, got

        sh("ip route add default via 10.0.1.1 dev eth0 metric 300")
        got = {(e.kind, e.name) for e in drain()}
        assert ("route", "") in got, got

        # noise from containers and bridges must not wake the service
        sh("ip link add docker0 type dummy && ip link set docker0 up && ip addr add 172.17.0.1/16 dev docker0")
        sh("ip link add veth1234 type veth peer name veth5678 && ip link set veth1234 up")
        got = drain()
        assert not [e for e in got if e.name in ("docker0", "veth1234", "veth5678")], got
    ''')


def test_our_own_route_does_not_wake_the_service():
    in_namespace('''
        sock = netlink.open_socket()
        time.sleep(0.1)
        try:
            while True:
                sock.recv(65535)
        except BlockingIOError:
            pass
        assert routing.apply_plan(plan())["ok"]
        time.sleep(0.3)
        events = []
        while True:
            try:
                events += netlink.parse(sock.recv(65535))
            except BlockingIOError:
                break
        assert [e for e in events if e.kind == "route"] == [], events
    ''')


# ---------- probes over one connection, for real ----------

@pytest.mark.skipif(not shutil.which("nsenter"), reason="needs nsenter")
def test_a_probe_tells_a_working_connection_from_a_dead_one():
    """eth0 reaches a server in a second namespace. eth1 reaches a peer with nothing listening."""
    in_namespace('''
        isp = subprocess.Popen(["unshare", "-n", "sleep", "60"])
        try:
            time.sleep(0.3)
            sh(f"ip link set peer0 netns {isp.pid}")
            sh(f"ip link set peer1 netns {isp.pid}")
            def isp_sh(cmd):
                return sh(f"nsenter -t {isp.pid} -n sh -c '{cmd}'")
            isp_sh("ip link set lo up; ip link set peer0 up; ip link set peer1 up;"
                   " ip addr add 10.0.1.1/24 dev peer0; ip addr add 10.0.2.1/24 dev peer1")
            # eth1 is a dead uplink: packets go out, nothing ever comes back. (The far side owns 10.0.1.1
            # and would otherwise answer on any interface.)
            isp_sh("ip route add blackhole 10.0.2.2/32")
            server = subprocess.Popen(["nsenter", "-t", str(isp.pid), "-n", sys.executable, "-c",
                "import socket;s=socket.socket();s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1);"
                "s.bind(('10.0.1.1',8443));s.listen(8)\\nwhile True: s.accept()"])
            time.sleep(0.5)
            assert health.tcp_probe("eth0", "10.0.1.1", 8443, timeout=3) is True
            assert health.tcp_probe("eth1", "10.0.2.1", 8443, timeout=3) is False   # nothing listens there
            assert health.probe_connection("eth0", [("10.0.2.1", 8443), ("10.0.1.1", 8443)]) is True
            assert health.probe_connection("eth1", [("10.0.1.1", 8443)]) is False
            # binding to eth1 must not leak out through eth0, even though eth0 could reach the server
            server.kill()
        finally:
            isp.kill()
    ''', timeout=90)


# ---------- a phone on a USB cable, its proxy running, and the laptop's own Wi-Fi ----------

USB_NAMES = ("wlan0", "usb0")
USB_NETS = ("10.0.2", "192.168.42")  # the phone is the USB link's gateway, 192.168.42.1

PHONE = """
    # tun0 stands in for the tunnel program's device.
    sh("ip link add tun0 type dummy && ip link set tun0 up")
    CFG = Tun2SocksConfig(proxy_mode="manual", proxy_ip="192.168.42.1", tun_interface="tun0")
"""


def test_usb_phone_with_proxy_plus_laptop_wifi():
    """The wanted setup: Wi-Fi + the phone's data through its proxy. The USB link itself carries the
    tunnel, so it stays out of the shared route (otherwise the phone would be counted twice)."""
    in_namespace(PHONE + """
    p = plan()
    assert p.tun_up and p.proxy_underlying == "usb0" and p.proxy_gateway == "192.168.42.1", p
    assert [u.name for u in p.uplinks] == ["wlan0", "tun0"], p.uplinks
    assert routing.apply_plan(p)["ok"]
    pin = ip("route show 192.168.42.1/32")
    assert "192.168.42.1 dev usb0" in pin and "metric 5" in pin, pin   # tunnel traffic can never loop
    r = managed()
    assert "via 10.0.2.1 dev wlan0" in r and "dev tun0" in r and "usb0" not in r, r
    """, names=USB_NAMES, nets=USB_NETS)


def test_usb_phone_without_the_proxy_is_just_another_connection():
    in_namespace("""
    CFG = Tun2SocksConfig(proxy_mode="auto")   # no tunnel device exists
    p = plan()
    assert not p.tun_up and sorted(u.name for u in p.uplinks) == ["usb0", "wlan0"], p.uplinks
    assert routing.apply_plan(p)["ok"] and managed().count("nexthop") == 2
    """, names=USB_NAMES, nets=USB_NETS)


def test_stopping_the_proxy_returns_the_usb_link_to_the_shared_route():
    in_namespace(PHONE + """
    routing.apply_plan(plan())
    sh("ip link set tun0 down")
    p = plan()
    assert not p.tun_up and sorted(u.name for u in p.uplinks) == ["usb0", "wlan0"], p.uplinks
    assert routing.apply_plan(p)["ok"]
    assert managed().count("nexthop") == 2 and "tun0" not in managed()
    assert ip("route show 192.168.42.1/32").strip() == ""   # the pin is gone with the tunnel
    """, names=USB_NAMES, nets=USB_NETS)


def test_a_closed_proxy_app_takes_the_tunnel_out_of_the_route_but_keeps_the_pin():
    in_namespace(PHONE + """
    state_file.record_health(["tun0"])           # what the service records when the proxy stops answering
    p = plan()
    assert [u.name for u in p.uplinks] == ["wlan0"] and p.unhealthy == ["tun0"], p
    assert routing.apply_plan(p)["ok"]
    assert "tun0" not in managed() and "dev wlan0" in managed(), managed()
    assert "192.168.42.1 dev usb0" in ip("route show 192.168.42.1/32")   # still pinned: no loop when it returns
    state_file.record_health([])
    assert [u.name for u in plan().uplinks] == ["wlan0", "tun0"]
    """, names=USB_NAMES, nets=USB_NETS)


# ---------- the background service, running for real ----------

def test_the_service_applies_at_start_reacts_to_the_kernel_and_leaves_routes_when_stopped():
    """`run_forever` as root in a private network: real netlink, real routes, real SIGTERM."""
    in_namespace("""
    import signal, threading
    daemon.DEBOUNCE = 0.2
    daemon.MIN_APPLY_GAP = 0.2
    cfg = tmp / "config.env"
    cfg.write_text('PROXY_MODE="off"\\nHEALTH_CHECK="off"\\n')
    seen = {}

    def drive():
        time.sleep(1.5)
        seen["start"] = managed()                  # the service applied by itself, once, at start
        sh("ip link set eth1 down")                # a connection goes away
        time.sleep(2.5)
        seen["after_loss"] = managed()             # ...and the service noticed from the kernel alone
        sh("ip link set eth1 up")
        sh("ip route add default via 10.0.2.1 dev eth1 metric 200")
        time.sleep(2.5)
        seen["after_return"] = managed()
        os.kill(os.getpid(), signal.SIGTERM)       # systemctl stop

    threading.Thread(target=drive, daemon=True).start()
    rc = daemon.run_forever(str(cfg), str(tmp / "no-weights"))
    assert rc == 0
    assert seen["start"].count("nexthop") == 2, seen
    assert "eth1" not in seen["after_loss"] and "nexthop" not in seen["after_loss"], seen
    assert seen["after_return"].count("nexthop") == 2, seen
    assert managed().count("nexthop") == 2        # stopping the service leaves the routes alone
    assert state_file.read()["apply"]["ok"]
    """, timeout=90)


def test_the_service_pauses_a_dead_connection_for_real():
    """eth0 reaches a server, eth1 does not. The service must pause eth1 by itself."""
    in_namespace("""
    import signal, threading
    daemon.DEBOUNCE = 0.2
    daemon.MIN_APPLY_GAP = 0.2
    daemon.FIRST_PROBE_DELAY = 0.3
    daemon.PROBE_INTERVAL = 0.4
    _probe = health.probe_connection
    health.probe_connection = lambda iface, targets, **kw: _probe(iface, targets, timeout=0.5)

    isp = subprocess.Popen(["unshare", "-n", "sleep", "60"])
    time.sleep(0.3)
    sh(f"ip link set peer0 netns {isp.pid}")
    sh(f"ip link set peer1 netns {isp.pid}")
    sh(f"nsenter -t {isp.pid} -n sh -c 'ip link set lo up; ip link set peer0 up; ip link set peer1 up;"
       " ip addr add 10.0.1.1/24 dev peer0; ip addr add 10.0.2.1/24 dev peer1'")
    # The far side owns 10.0.1.1, and Linux accepts packets for its own addresses on any
    # interface. So eth1's packets would arrive too. Make eth1 a real dead uplink: the link
    # is up and packets go out, but nothing ever comes back.
    sh(f"nsenter -t {isp.pid} -n ip route add blackhole 10.0.2.2/32")
    server = subprocess.Popen(["nsenter", "-t", str(isp.pid), "-n", sys.executable, "-c",
        "import socket;s=socket.socket();s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1);"
        "s.bind(('10.0.1.1',8443));s.listen(8)\\nwhile True: s.accept()"])
    time.sleep(0.5)

    cfg = tmp / "config.env"
    cfg.write_text('PROXY_MODE="off"\\nHEALTH_TARGETS="10.0.1.1:8443"\\n')
    seen = {}

    def drive():
        time.sleep(1.0)
        seen["early"] = managed()
        time.sleep(8)
        seen["late"] = managed()
        seen["paused"] = state_file.paused_connections()
        os.kill(os.getpid(), signal.SIGTERM)

    threading.Thread(target=drive, daemon=True).start()
    try:
        daemon.run_forever(str(cfg), str(tmp / "no-weights"))
    finally:
        server.kill(); isp.kill()
    assert seen["early"].count("nexthop") == 2, seen            # both used before the checks learn anything
    assert seen["paused"] == ["eth1"], seen                      # only the dead one is paused
    assert "eth1" not in seen["late"] and "dev eth0" in seen["late"], seen
    """, timeout=120)


def test_the_unit_files_can_be_enabled(tmp_path):
    """Check, on a scratch folder instead of the real system, that systemd accepts and enables our units."""
    import shutil as _sh
    if not _sh.which("systemctl"):
        pytest.skip("needs systemctl")
    from smart_routing import systemd_nm

    root = tmp_path / "root"
    for name, system in (("daemon_unit", True), ("notify_path", False), ("notify_service", False)):
        spec = systemd_nm.ASSETS[name]
        dst = root / str(spec["dst"]).lstrip("/")
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes(systemd_nm.render_asset(spec["src"]))
    sysd = subprocess.run(["systemctl", f"--root={root}", "enable", "smart-routing.service"], capture_output=True, text=True)
    glob = subprocess.run(["systemctl", f"--root={root}", "--global", "enable", "smart-routing-notify.path"],
                          capture_output=True, text=True)
    assert sysd.returncode == 0, sysd.stderr
    assert glob.returncode == 0, glob.stderr
    assert (root / "etc/systemd/system/multi-user.target.wants/smart-routing.service").is_symlink()
    assert (root / "etc/systemd/user/default.target.wants/smart-routing-notify.path").is_symlink()
    check = subprocess.run(["systemctl", f"--root={root}", "--global", "is-enabled", "smart-routing-notify.path"],
                           capture_output=True, text=True)
    assert check.stdout.strip() == "enabled", check
