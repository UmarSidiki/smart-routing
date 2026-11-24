from types import SimpleNamespace
from smart_routing import discovery
from smart_routing.models import InterfaceInfo


def test_plan_excludes_proxy_underlying_when_tun_up(monkeypatch):
    cfg = SimpleNamespace(proxy_ip="172.19.206.17", tun_interface="tun0")
    ifaces = [
        InterfaceInfo(name="wlan0", state="UP", ipv4=["172.19.206.38"], gateway="172.19.206.17", is_candidate=True),
        InterfaceInfo(name="enp5s0f3u1", state="UP", ipv4=["10.0.0.2"], gateway="10.0.0.1", is_candidate=True),
        InterfaceInfo(name="tun0", state="UP", ipv4=["10.250.0.1"], gateway=None, is_tun=True),
    ]
    monkeypatch.setattr(discovery, "get_interfaces", lambda: ifaces)
    monkeypatch.setattr(discovery, "find_proxy_underlying", lambda ip, tun_if: "wlan0")
    monkeypatch.setattr(discovery, "load_weights", lambda p: {"tun0": 2, "enp5s0f3u1": 3})
    plan = discovery.build_route_plan(cfg)
    names = [u.name for u in plan.uplinks]
    assert "wlan0" not in names
    assert "tun0" in names
    assert "enp5s0f3u1" in names
    assert plan.proxy_underlying == "wlan0"


def test_plan_includes_wlan_when_tun_down(monkeypatch):
    cfg = SimpleNamespace(proxy_ip="172.19.206.17", tun_interface="tun0")
    ifaces = [
        InterfaceInfo(name="wlan0", state="UP", ipv4=["192.168.1.5"], gateway="192.168.1.1", is_candidate=True),
        InterfaceInfo(name="tun0", state="DOWN", ipv4=[], gateway=None, is_tun=True),
    ]
    monkeypatch.setattr(discovery, "get_interfaces", lambda: ifaces)
    monkeypatch.setattr(discovery, "find_proxy_underlying", lambda ip, tun_if: "wlan0")
    monkeypatch.setattr(discovery, "load_weights", lambda p: {})
    plan = discovery.build_route_plan(cfg)
    names = [u.name for u in plan.uplinks]
    assert names == ["wlan0"]
    assert not plan.tun_up
