"""The support report hides private details, and keeps what maintainers need."""
import pytest

from smart_routing import cli, report


def test_timestamps_survive_and_ipv6_is_hidden():
    line = "Dec 01 12:34:56 host smart-multipath[1]: link fe80::1c2b:3dff:fe4a:5b6c and 2001:db8:85a3::8a2e:370:7334 up"
    out = report.redact(line)
    assert "12:34:56" in out
    assert "fe80" not in out and "2001:db8" not in out and out.count("<ipv6>") == 2


@pytest.mark.parametrize("clock", ["00:00:01", "23:59:59", "1:2:3", "12:34"])
def test_clock_times_are_never_mistaken_for_addresses(clock):
    assert report.redact(f"at {clock} it ran") == f"at {clock} it ran"


def test_hardware_addresses_are_hidden():
    out = report.redact("link a4:5e:60:c1:22:9f and A4-5E-60-C1-22-9F")
    assert "a4:5e" not in out.lower() and out.count("xx:xx:xx:xx:xx:xx") == 2


def test_public_addresses_are_hidden_but_home_network_addresses_stay():
    out = report.redact("via 192.168.1.1 and 10.0.0.2 and 172.20.1.1 and 100.64.3.4 and 127.0.0.1 "
                        "reached 8.8.8.8 and 93.184.216.34")
    for kept in ("192.168.1.1", "10.0.0.2", "172.20.1.1", "100.64.3.4", "127.0.0.1"):
        assert kept in out
    assert "8.8.8.8" not in out and "93.184.216.34" not in out and out.count("<public-ip>") == 2


def test_version_numbers_are_left_alone_unless_they_could_be_an_address():
    assert report.redact("python 3.14.10 kernel 7.3.6-3-cachyos") == "python 3.14.10 kernel 7.3.6-3-cachyos"
    assert report.redact("1.2.3.999") == "1.2.3.999"  # not a valid address
    # A four-part number that is a valid public address is hidden. For a privacy tool that is the safe mistake.
    assert report.redact("build 93.184.216.34") == "build <public-ip>"


def test_wifi_names_are_hidden_even_with_apostrophes():
    out = report.redact("Whitelisted network 'Alex's Pixel 8' connected on wlan0")
    assert "Pixel" not in out and "Alex" not in out and out == "Whitelisted network '<name>' connected on wlan0"
    out = report.redact('connection "Home WiFi" up')
    assert "Home" not in out and out == 'connection "<name>" up'


def test_wifi_names_with_other_quote_styles_are_hidden():
    for line in ("network 'My \"Cafe\" Net' joined", "SSID \"Tom's Place\" found", "Wi-Fi 'a' ok"):
        out = report.redact(line)
        assert "<name>" in out and "Cafe" not in out and "Tom" not in out


def test_the_user_name_and_home_folder_are_hidden():
    out = report.redact("/home/alex/.config/tun2socks/config.env owned by alex", user="alex", home="/home/alex")
    assert "alex" not in out and "~/.config/tun2socks/config.env" in out and "<user>" in out


def test_short_or_root_user_names_are_left_alone():
    assert report.redact("root ran it", user="root", home="/root") == "root ran it"
    assert report.redact("al ran it", user="al", home="/home/al") == "al ran it"


def test_an_empty_home_does_not_mangle_the_text():
    assert report.redact("a/b", user="", home="") == "a/b"
    assert report.redact("a/b", user="", home="/") == "a/b"


STATUS = {
    "enabled": True,
    "applied_at": None,
    "config": {"proxy_mode": "auto", "health_check": "on", "desktop_alerts": "on", "proxy_ip": "203.0.113.50"},
    "plan": {"uplinks": [{"name": "eth0", "weight": 2}, {"name": "wlan0", "weight": 1}], "unhealthy": ["wlan0"],
             "switched_off": [], "warnings": ["Pixel Wi-Fi has no internet right now, so it is paused."], "tun_up": False},
    "last_event": {"name": "proxy-not-found", "time": 1},
    "ipv6_risk": None,
}


@pytest.fixture
def quiet(monkeypatch):
    monkeypatch.setattr(report, "_run", lambda cmd, timeout=8.0: "")
    monkeypatch.setattr(report.notify, "server_present", lambda: True)
    monkeypatch.setattr(report.notify, "do_not_disturb", lambda: "off")


def test_the_report_says_what_maintainers_need(quiet):
    text = report.collect(STATUS)
    for needed in ("Version:", "Program files:", "System:", "Desktop:", "Tools:", "Background service:",
                   "Sharing: eth0 (share 2), wlan0 (share 1)", "Paused: wlan0", "Last proxy event: proxy-not-found",
                   "has no internet right now", "Recent log lines:", "Alert program running: yes"):
        assert needed in text, needed


def test_the_report_never_includes_the_phone_proxy_address(quiet):
    assert "203.0.113.50" not in report.collect(STATUS)


def test_the_finished_report_is_redacted(quiet, monkeypatch):
    monkeypatch.setattr(report, "_run", lambda cmd, timeout=8.0: "Dec 01 10:00:01 h x: 8.8.8.8 a4:5e:60:c1:22:9f network 'Secret Wifi'")
    out = report.render(STATUS)
    assert "10:00:01" in out and "8.8.8.8" not in out and "a4:5e" not in out and "Secret" not in out


def test_the_command_prints_it(quiet, monkeypatch, capsys):
    monkeypatch.setattr(report, "render", lambda status=None: "Smart Routing report\n")
    assert cli.main(["report"]) == 0
    assert capsys.readouterr().out == "Smart Routing report\n"


def test_ages_are_plain():
    import time

    now = int(time.time())
    assert report._age(now - 5) == "5 seconds ago" and report._age(now - 600) == "10 minutes ago"
    assert report._age(now - 7200) == "2 hours ago" and report._age(None) == "never" and report._age("x") == "never"
