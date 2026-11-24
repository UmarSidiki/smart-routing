from pathlib import Path

from smart_routing import config, ipv6, plain, systemd_nm


def test_setup_report_plain_and_no_json():
    res = {
        "ok": True,
        "dry_run": False,
        "results": [
            {"name": "os", "status": "ok", "detail": "{}"},
            {"name": "smart_multipath", "status": "installed"},
            {"name": "sysctl", "status": "unchanged"},
        ],
        "dependencies": [{"name": "tun2socks", "ok": False}],
    }
    text = plain.describe_setup(res)
    assert text.startswith("Setup is done.")
    assert "Sharing script: installed" in text
    assert "Missing software: tun2socks" in text
    assert "{" not in text


def test_setup_report_failure_and_dry_run():
    failed = {"results": [{"name": "deps", "status": "failed", "detail": "no network"}]}
    assert "did not finish" in plain.describe_setup(failed)
    assert "no network" in plain.describe_setup(failed)
    dry = {"dry_run": True, "results": [{"name": "sysctl", "status": "would-install"}]}
    assert "Nothing was changed" in plain.describe_setup(dry)


def test_check_and_verify_reports():
    assert "Everything looks fine" in plain.describe_check({"dependencies": [], "files": [], "config_errors": []})
    assert "Missing software:" in plain.describe_check({"dependencies": [{"name": "nmcli", "ok": False}]})
    assert "Yes, it is working" in plain.describe_verify({"checks": [{"name": "x", "ok": True}]})
    bad = plain.describe_verify({"checks": [{"name": "proxy host route present", "ok": False}]})
    assert "route that protects your phone connection" in bad


def test_user_home_override_and_default(monkeypatch):
    monkeypatch.setenv("SMART_ROUTING_HOME", "/tmp/somebody")
    assert config.user_home() == Path("/tmp/somebody")
    monkeypatch.delenv("SMART_ROUTING_HOME")
    monkeypatch.delenv("PKEXEC_UID", raising=False)
    monkeypatch.delenv("SUDO_UID", raising=False)
    assert config.user_home() == Path.home()


def test_asset_template_gets_real_home(monkeypatch):
    monkeypatch.setenv("SMART_ROUTING_HOME", "/home/alex")
    rendered = systemd_nm.render_asset(systemd_nm.RESOURCE_DIR / "tun2socks.service").decode()
    assert "EnvironmentFile=/home/alex/.config/tun2socks/config.env" in rendered
    assert "@USER_HOME@" not in rendered


def test_ipv6_check_only_when_tunnel_up_and_global_ipv6(monkeypatch):
    monkeypatch.setattr(ipv6, "has_global_ipv6", lambda i: True)
    monkeypatch.setattr(ipv6, "connection_name", lambda i: "PixelHotspot")
    assert ipv6.check({"tun_up": False, "proxy_underlying": "wlan0"}) is None
    assert ipv6.check({"tun_up": True, "proxy_underlying": None}) is None
    assert ipv6.check({"tun_up": True, "proxy_underlying": "wlan0"}) == {"interface": "wlan0", "connection": "PixelHotspot"}
    monkeypatch.setattr(ipv6, "has_global_ipv6", lambda i: False)
    assert ipv6.check({"tun_up": True, "proxy_underlying": "wlan0"}) is None


def test_ipv6_fix_rejects_option_like_name():
    ok, _ = ipv6.fix("--help", "wlan0")
    assert ok is False


def test_sysctl_file_and_reload_get_different_names():
    res = {"results": [
        {"name": "sysctl", "status": "unchanged"},
        {"name": "sysctl", "status": "ok"},
    ]}
    text = plain.describe_setup(res)
    assert "System network settings: already fine" in text
    assert "Apply network settings: done" in text
