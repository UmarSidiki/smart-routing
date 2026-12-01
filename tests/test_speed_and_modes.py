import http.server
import threading
from types import SimpleNamespace

import pytest

from smart_routing import config, discovery, plain, speedtest
from smart_routing.models import InterfaceInfo


# ---------- speed test against a local server ----------

class _Body(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/missing"):
            self.send_response(404)
            self.end_headers()
            return
        size = 2_000_000
        self.send_response(200)
        self.send_header("Content-Length", str(size))
        self.end_headers()
        try:
            self.wfile.write(b"x" * size)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def log_message(self, *a):
        pass


@pytest.fixture(scope="module")
def server():
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _Body)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    yield f"http://127.0.0.1:{srv.server_address[1]}"
    srv.shutdown()


def test_probe_reads_data_and_reports_speed(server):
    r = speedtest.probe(None, server + "/file", seconds=2)
    assert r["ok"] and r["bytes"] > 1_000_000 and r["mbps"] > 0
    assert r["latency_ms"] is not None
    assert speedtest.verdict(r) == "Working"


def test_probe_bound_to_one_adapter(server):
    r = speedtest.probe("lo", server + "/file", seconds=2)
    if not r["ok"] and "root" in r["error"]:
        pytest.skip("kernel needs root for SO_BINDTODEVICE")
    assert r["ok"], r["error"]


def test_probe_reports_server_error_plainly(server):
    r = speedtest.probe(None, server + "/missing")
    assert not r["ok"] and "404" in r["error"]
    assert speedtest.verdict(r) == "No internet"


def test_probe_never_raises_on_bad_input():
    assert not speedtest.probe(None, "ftp://nope")["ok"]
    assert not speedtest.probe("does-not-exist0", "http://127.0.0.1:9/")["ok"]


def test_combined_adds_parallel_streams(server):
    r = speedtest.test_combined(server + "/file", seconds=2, streams=4)
    assert r["ok"] and r["streams"] == 4 and r["mbps"] > 0


def test_verdict_slow():
    assert speedtest.verdict({"ok": True, "mbps": 0.4, "latency_ms": 50}) == "Slow"
    assert speedtest.verdict({"ok": True, "mbps": 50, "latency_ms": 2000}) == "Slow"


def test_speed_text_is_plain():
    res = [
        {"iface": "eno1", "ok": True, "mbps": 40.0, "latency_ms": 12.0, "verdict": "Working"},
        {"iface": "tun0", "ok": False, "error": "Timed out.", "verdict": "No internet"},
    ]
    text = speedtest.describe_speed(res, {"ok": True, "mbps": 38.0}, {"eno1": "Ethernet", "tun0": "Proxy tunnel"})
    assert "Ethernet: 40.0 Mbps" in text and "Proxy tunnel: No internet" in text
    assert "All together: 38.0 Mbps" in text


# ---------- proxy modes, detection, switch ----------

def _ifaces():
    return [
        InterfaceInfo(name="wlan0", state="UP", ipv4=["172.19.206.38"], gateway="172.19.206.17", is_candidate=True),
        InterfaceInfo(name="enp5s0f3u1", state="UP", ipv4=["10.0.0.2"], gateway="10.0.0.1", is_candidate=True),
        InterfaceInfo(name="tun0", state="UP", ipv4=[], gateway=None, is_tun=True),
    ]


def _plan(monkeypatch, cfg, weights=None, detected=None):
    monkeypatch.setattr(discovery, "get_interfaces", _ifaces)
    monkeypatch.setattr(discovery, "find_proxy_underlying", lambda ip, tun, **kw: "wlan0")
    monkeypatch.setattr(discovery, "load_weights", lambda p: weights or {})
    monkeypatch.setattr(discovery, "detect_proxy", lambda: detected)
    return discovery.build_route_plan(cfg)


def test_mode_off_ignores_the_tunnel(monkeypatch):
    cfg = SimpleNamespace(proxy_ip="172.19.206.17", tun_interface="tun0", proxy_mode="off")
    plan = _plan(monkeypatch, cfg)
    assert not plan.tun_up and plan.proxy_underlying is None
    assert sorted(u.name for u in plan.uplinks) == ["enp5s0f3u1", "wlan0"]


def test_auto_finds_proxy_from_running_tun2socks(monkeypatch):
    cfg = SimpleNamespace(proxy_ip="", tun_interface="tun0", proxy_mode="auto")
    plan = _plan(monkeypatch, cfg, detected={"ip": "172.19.206.17", "port": "1080"})
    assert plan.proxy_ip == "172.19.206.17" and plan.proxy_underlying == "wlan0"
    assert "wlan0" not in [u.name for u in plan.uplinks]


def test_manual_does_not_guess(monkeypatch):
    cfg = SimpleNamespace(proxy_ip="", tun_interface="tun0", proxy_mode="manual")
    plan = _plan(monkeypatch, cfg, detected={"ip": "1.2.3.4", "port": "1"})
    assert plan.proxy_ip is None


def test_no_proxy_at_all_still_works(monkeypatch):
    cfg = SimpleNamespace(proxy_ip="", tun_interface="tun0", proxy_mode="auto")
    monkeypatch.setattr(discovery, "get_interfaces", lambda: [i for i in _ifaces() if i.name != "tun0"])
    monkeypatch.setattr(discovery, "load_weights", lambda p: {})
    monkeypatch.setattr(discovery, "detect_proxy", lambda: None)
    plan = discovery.build_route_plan(cfg)
    assert sorted(u.name for u in plan.uplinks) == ["enp5s0f3u1", "wlan0"]
    assert not plan.warnings


def test_weight_zero_switches_a_connection_off(monkeypatch):
    cfg = SimpleNamespace(proxy_ip="", tun_interface="tun0", proxy_mode="off")
    plan = _plan(monkeypatch, cfg, weights={"enp5s0f3u1": 0})
    assert [u.name for u in plan.uplinks] == ["wlan0"]
    assert plan.switched_off == ["enp5s0f3u1"]


def test_more_adapter_names_are_connections():
    for n in ["ens3", "eth0", "wlp2s0", "wwan0", "enp3s0", "wlan1"]:
        assert discovery.is_candidate_iface(n), n
    for n in ["docker0", "br-1a2b", "veth12", "virbr0", "tun0", "tap0", "lo", "wg0"]:
        assert not discovery.is_candidate_iface(n), n


def test_tun2socks_cmdline_parse():
    got = config.parse_tun2socks_cmdline("405300 /usr/bin/tun2socks -device tun1 -proxy socks5://10.1.2.3:9050")
    assert got == {"type": "socks5", "ip": "10.1.2.3", "port": "9050", "tun_interface": "tun1"}
    assert config.parse_tun2socks_cmdline("firefox --no-remote") is None


def test_config_round_trip_with_new_keys(tmp_path):
    p = tmp_path / "config.env"
    c = config.Tun2SocksConfig(proxy_mode="off", speedtest_url="https://example.com/f?a=1&b=2")
    c.extra["MY_KEY"] = "keepme"
    c.save(p)
    back = config.Tun2SocksConfig.load(p)
    assert back.proxy_mode == "off" and back.speedtest_url.endswith("a=1&b=2")
    assert back.extra["MY_KEY"] == "keepme" and back.validate() == []


def test_config_rejects_bad_mode_and_url():
    assert config.Tun2SocksConfig(proxy_mode="sometimes").validate()
    assert config.Tun2SocksConfig(speedtest_url="ftp://x").validate()
    assert config.Tun2SocksConfig(speedtest_url="https://x/$(id)").validate()


def test_weights_file_keeps_zero(tmp_path):
    p = tmp_path / "w"
    config.save_weights({"eno1": 0, "wlan0": 3}, p)
    assert config.load_weights(p) == {"eno1": 0, "wlan0": 3}


def test_optional_software_is_not_a_problem():
    res = {"dependencies": [{"name": "tun2socks", "ok": False, "optional": True}], "files": [], "config_errors": []}
    assert "Everything looks fine" in plain.describe_check(res)
    setup = {"results": [], "dependencies": res["dependencies"]}
    assert "Optional, not installed: tun2socks" in plain.describe_setup(setup)
    assert "Missing software" not in plain.describe_setup(setup)


def test_tunnel_without_known_proxy_is_not_used(monkeypatch):
    # Automatic mode, a tun0 exists, but no tun2socks is running and no address is set.
    cfg = SimpleNamespace(proxy_ip="", tun_interface="tun0", proxy_mode="auto")
    plan = _plan(monkeypatch, cfg, detected=None)
    assert not plan.tun_up and plan.proxy_underlying is None
    assert sorted(u.name for u in plan.uplinks) == ["enp5s0f3u1", "wlan0"]
    assert not plan.warnings  # automatic: quietly ignore, it may be a VPN


def test_manual_mode_with_no_address_warns(monkeypatch):
    cfg = SimpleNamespace(proxy_ip="", tun_interface="tun0", proxy_mode="manual")
    plan = _plan(monkeypatch, cfg)
    assert "tun0" not in [u.name for u in plan.uplinks]
    assert plan.warnings and "no address" in plan.warnings[0]


def test_gateway_ignores_the_shared_route():
    # What `ip -j route show default dev wlan9` returns after Smart Routing shared two connections.
    routes = [
        {"dst": "default", "metric": 10, "flags": [], "nexthops": [
            {"gateway": "10.1.0.1", "dev": "eth9", "weight": 1},
            {"gateway": "10.2.0.1", "dev": "wlan9", "weight": 1}]},
        {"dst": "default", "gateway": "10.2.0.1", "dev": "wlan9", "metric": 600},
    ]
    assert discovery.pick_gateway(routes) == "10.2.0.1"
    assert discovery.pick_gateway([routes[0]]) is None
    assert discovery.pick_gateway([
        {"dst": "default", "gateway": "10.9.9.9", "dev": "x", "metric": 700},
        {"dst": "default", "gateway": "10.2.0.1", "dev": "x", "metric": 100}]) == "10.2.0.1"
