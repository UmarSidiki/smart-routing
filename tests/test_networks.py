"""Picking networks instead of typing them, and finding which ones have a proxy."""
import subprocess

from smart_routing import networks

NMCLI = """\
Home Wi-Fi:802-11-wireless:wlan0:activated
Wired connection 2:802-3-ethernet:enp5s0f3u1i1:activated
lo:loopback:lo:activated
Connecting...:802-11-wireless::
Google Pixel 8:802-11-wireless::
Google Pixel 8:802-11-wireless::
Google Pixel 8:802-11-wireless::
Hotel Wi-Fi:802-11-wireless::
docker0:bridge:docker0:activated
Work VPN:vpn::
Cafe\\: Free\\\\Wifi:802-11-wireless::
Wired connection 1:802-3-ethernet::
"""


def names(entries):
    return [e["name"] for e in entries]


def test_names_with_colons_and_backslashes_are_read_whole():
    assert networks.split_terse(r"Cafe\: Free\\Wifi:802-11-wireless::") == ["Cafe: Free\\Wifi", "802-11-wireless", "", ""]
    assert networks.split_terse("a:b") == ["a", "b"]
    assert networks.split_terse("") == [""]


def test_only_wifi_and_cable_are_offered_and_each_name_once():
    got = networks.parse_connections(NMCLI)
    assert names(got).count("Google Pixel 8") == 1
    for hidden in ("lo", "docker0", "Work VPN"):
        assert hidden not in names(got)
    assert "Cafe: Free\\Wifi" in names(got)
    assert {e["kind"] for e in got} == {"Wi-Fi", "Cable"}


def test_networks_connected_now_come_first_then_by_name():
    got = networks.parse_connections(NMCLI)
    assert names(got)[:2] == ["Home Wi-Fi", "Wired connection 2"]
    rest = names(got)[2:]
    assert rest == sorted(rest, key=str.casefold)
    assert got[0]["active"] and got[0]["device"] == "wlan0" and not got[-1]["active"]


def test_a_name_saved_twice_counts_as_connected_if_either_is():
    text = "Home:802-11-wireless::\nHome:802-11-wireless:wlan0:activated\n"
    (e,) = networks.parse_connections(text)
    assert e["active"] and e["device"] == "wlan0"


def test_odd_lines_do_not_crash():
    assert networks.parse_connections("\n\nonly:two\nname::\n:802-11-wireless:x:activated\n") == []


def test_no_networkmanager_means_an_empty_list(monkeypatch):
    def boom(*a, **k):
        raise FileNotFoundError("nmcli")

    monkeypatch.setattr(networks.subprocess, "run", boom)
    assert networks.saved_networks() == []
    monkeypatch.setattr(networks.subprocess, "run", lambda *a, **k: subprocess.CompletedProcess([], 8, "", "not running"))
    assert networks.saved_networks() == []


# ---------- finding which connected networks have a proxy ----------

CONNECTED = networks.parse_connections(NMCLI)


def test_the_scan_reports_the_networks_that_answer_and_only_those():
    answers = {("enp5s0f3u1i1", "192.168.42.129", 1080): True}
    gws = {"wlan0": "192.168.1.1", "enp5s0f3u1i1": "192.168.42.129"}
    got = networks.find_proxies(
        [1080], CONNECTED, gateway=gws.get, probe=lambda d, h, p, t: answers.get((d, h, p), False))
    assert got == [{"name": "Wired connection 2", "device": "enp5s0f3u1i1", "address": "192.168.42.129", "port": 1080}]


def test_the_scan_only_looks_at_connected_networks_and_never_sends_data():
    probed = []
    networks.find_proxies([1080], CONNECTED, gateway=lambda d: "10.0.0.1",
                          probe=lambda d, h, p, t: probed.append(d) or False)
    assert sorted(probed) == ["enp5s0f3u1i1", "wlan0"]   # not the saved-but-away networks


def test_a_network_without_a_gateway_is_skipped():
    got = networks.find_proxies([1080], CONNECTED, gateway=lambda d: None,
                                probe=lambda *a: (_ for _ in ()).throw(AssertionError("must not probe")))
    assert got == []


def test_each_network_is_reported_once_even_if_several_ports_answer():
    got = networks.find_proxies([1080, 8080], CONNECTED[:1], gateway=lambda d: "10.0.0.1", probe=lambda *a: True)
    assert len(got) == 1 and got[0]["port"] == 1080


def test_the_scan_checks_every_port_it_is_given():
    got = networks.find_proxies([1080, 8080], CONNECTED[:1], gateway=lambda d: "10.0.0.1",
                                probe=lambda d, h, p, t: p == 8080)
    assert got[0]["port"] == 8080


def test_nothing_is_ever_switched_on_by_the_scan():
    # It returns facts. Writing the list is the person's job (Settings, then Save).
    import inspect

    src = inspect.getsource(networks.find_proxies)
    assert "save_whitelist" not in src and "systemctl" not in src
