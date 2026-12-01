import subprocess
import sys

import pytest

from smart_routing import shares, traffic


def _fake_sys(tmp_path, name, rx, tx):
    d = tmp_path / name / "statistics"
    d.mkdir(parents=True, exist_ok=True)
    (d / "rx_bytes").write_text(f"{rx}\n")
    (d / "tx_bytes").write_text(f"{tx}\n")


def test_counters_and_rates(tmp_path):
    _fake_sys(tmp_path, "eno1", 1000, 500)
    first = traffic.read_counters(["eno1", "missing0"], tmp_path)
    assert first == {"eno1": (1000, 500)}
    _fake_sys(tmp_path, "eno1", 126000, 1500)
    second = traffic.read_counters(["eno1"], tmp_path)
    assert traffic.rates(first, second, 1.0) == {"eno1": (125000.0, 1000.0)}


def test_counter_reset_is_not_negative():
    assert traffic.rates({"a": (500, 500)}, {"a": (10, 10)}, 1.0) == {"a": (0.0, 0.0)}


def test_human_rate_and_bytes():
    assert traffic.human_rate(0) == "0"
    assert traffic.human_rate(125_000) == "1.0 Mbps"
    assert traffic.human_rate(5_000) == "40 kbps"
    assert traffic.human_bytes(1_500_000) == "1.5 MB"
    assert traffic.human_bytes(12) == "12 B"


def test_real_counters_readable():
    got = traffic.read_counters(["lo"])
    assert "lo" in got and got["lo"][0] >= 0


def test_shares_follow_speed():
    res = {
        "eno1": {"ok": True, "mbps": 80.0},
        "enp5s0f3u1": {"ok": True, "mbps": 8.0},
        "tun0": {"ok": True, "mbps": 0.2},
        "wlan0": {"ok": False, "mbps": 0.0},
    }
    got = shares.from_speeds(res)
    assert got == {"eno1": 5, "enp5s0f3u1": 1, "tun0": 1}
    assert "wlan0" not in got  # failed test: share left unchanged
    assert shares.from_speeds({"a": {"ok": True, "mbps": 10}, "b": {"ok": True, "mbps": 6}}) == {"a": 5, "b": 3}
    assert shares.from_speeds({}) == {}


def test_parse_assignments():
    assert shares.parse_assignments(["eno1=3", "tun0=0"]) == {"eno1": 3, "tun0": 0}
    for bad in (["eno1"], ["eno1=x"], ["bad name=1"], ["eno1=99"], ["eno1=-1"]):
        with pytest.raises(ValueError):
            shares.parse_assignments(bad)


def test_cli_shares_rejects_bad_input_before_asking_for_password():
    p = subprocess.run([sys.executable, "-m", "smart_routing.cli", "shares", "eno1=lots"],
                       capture_output=True, text=True)
    assert p.returncode == 2 and "NAME=NUMBER" in p.stderr


from smart_routing import plain  # noqa: E402
from smart_routing.names import friendly_name  # noqa: E402


def test_friendly_names():
    assert friendly_name("enp5s0f3u1") == "Phone (USB)"
    assert friendly_name("wlp2s0") == "Wi-Fi"
    assert friendly_name("wwan0") == "Mobile broadband"
    assert friendly_name("ens3") == "Ethernet"
    assert friendly_name("tun0") == "Proxy tunnel"


def test_log_lines_become_plain():
    L = "Nov 24 15:27:51 HP-Pavilion15G smart-multipath[423912]: "
    d = plain.describe_log_line(L + "Installed multipath default metric 10: enp5s0f3u1(via 10.50.233.253,w=1) tun0(dev,w=2)")
    assert d["time"] == "15:27:51" and d["text"] == "Sharing across: Phone (USB), Proxy tunnel (share 2)."
    assert not d["technical"]
    d = plain.describe_log_line(L + "Pinned 172.19.206.17/32 via 172.19.206.17 dev wlan0 metric 5")
    assert "172.19.206.17 always goes over Wi-Fi" in d["text"]
    assert plain.describe_log_line(L + "route: default metric 10")["technical"]
    assert plain.describe_log_line(L + "Another instance running, exiting")["technical"]
    d = plain.describe_log_line(L + "WARNING: tun0 up but could not determine underlying interface")
    assert d["level"] == "warn"
    d = plain.describe_log_line(L + "Installed single default metric 10 via tun0")
    assert d["text"] == "Only one connection is available: Proxy tunnel."
    d = plain.describe_log_line("Nov 24 15:00:00 host tun2socks-automator[1]: Easy Proxy Not Running")
    assert d["source"] == "Proxy" and d["level"] == "warn"
    assert plain.describe_log_line("") is None
    assert plain.describe_log_line("-- No entries --") is None


def test_log_runs_are_merged_and_repeats_dropped():
    L = "Nov 24 15:5{}:0{} host smart-multipath[1]: "
    lines = []
    for minute in (1, 2):  # two identical runs
        lines += [L.format(minute, 1) + "Pinned 1.2.3.4/32 via 1.2.3.4 dev wlan0 metric 5",
                  L.format(minute, 1) + "Installed multipath default metric 10: eno1(via 1.1.1.1,w=1) tun0(dev,w=1)"]
    lines += [L.format(3, 5) + "Installed single default metric 10 via tun0"]
    entries = [plain.describe_log_line(x) for x in lines]
    groups = plain.group_log_entries(entries)
    assert len(groups) == 2
    assert groups[0]["time"] == "15:52:01"          # the newer of the two identical runs
    assert groups[0]["text"].startswith("Sharing across: Ethernet, Proxy tunnel.")
    assert "Protected the proxy" in groups[0]["text"]
    assert groups[1]["text"] == "Only one connection is available: Proxy tunnel."


def test_a_usb_cable_with_a_port_path_name_is_named_as_usb():
    # `enp5s0f3u1i1` is a real name: PCI bus 5, then USB port 1, interface 1.
    for name in ("enp5s0f3u1i1", "enp5s0f3u1", "enp0s20f0u2i3", "usb0", "enx00e04c680001u4"):
        assert friendly_name(name) == "Phone (USB)", name
    for name in ("enp5s0", "eno1", "enp3s0f1", "eth0"):
        assert friendly_name(name) == "Ethernet", name
