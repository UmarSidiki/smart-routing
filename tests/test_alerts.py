"""Desktop alerts: sent from the user's own session, honest about what they know."""
import re
import subprocess

import pytest

from smart_routing import cli, installer, notify, plain, state_file, systemd_nm
from smart_routing.config import Tun2SocksConfig


def done(rc=0, out="", err=""):
    return subprocess.CompletedProcess([], rc, out, err)


@pytest.fixture
def desk(monkeypatch, tmp_path):
    """A fake desktop: records calls, and can be switched between behaviours."""

    class Desk:
        server = True
        accepts = True
        inhibited = "b false\n"
        calls = []

    d = Desk()
    d.calls = []

    def fake_bus(*args, timeout=5.0):
        d.calls.append(args)
        if args[0] == "call" and args[4] == "GetServerInformation":
            return done(0, 'ssss "Plasma" "KDE" "6.8" "1.2"\n') if d.server else done(1, "", "no service")
        if args[0] == "get-property":
            return done(0, d.inhibited) if d.inhibited is not None else done(1, "", "no such property")
        if args[0] == "call" and args[4] == "Notify":
            return done(0, "u 7\n") if d.accepts else done(1, "", "refused")
        raise AssertionError(args)

    monkeypatch.setattr(notify, "_bus", fake_bus)
    monkeypatch.setattr(state_file, "STATE_DIR", tmp_path / "run")
    monkeypatch.setattr(state_file, "STATE_PATH", tmp_path / "run" / "state.json")
    monkeypatch.setenv("XDG_STATE_HOME", str(tmp_path / "state"))
    monkeypatch.setenv("XDG_CURRENT_DESKTOP", "KDE")
    return d


def sent(desk):
    return [c for c in desk.calls if c[0] == "call" and c[4] == "Notify"]


# ---------- the D-Bus call ----------

def test_the_banner_call_has_the_right_shape(desk):
    assert notify.send("Title", "Body", notify.CRITICAL)
    (call,) = sent(desk)
    assert call[:5] == ("call", notify.SERVICE, notify.PATH, notify.SERVICE, "Notify")
    assert "susssasa{sv}i" in call
    assert call[call.index("susssasa{sv}i") + 1] == "Smart Routing"
    i = call.index("urgency")
    assert call[i:i + 3] == ("urgency", "y", "2")
    assert ("desktop-entry", "s", "smart-routing") == call[call.index("desktop-entry"):call.index("desktop-entry") + 3]
    assert call[-1] == "8000"  # not "-1": busctl reads that as an option


def test_a_refused_banner_is_reported(desk):
    desk.accepts = False
    assert notify.send("T", "B") is False


def test_busctl_missing_or_hung_is_not_a_crash(monkeypatch):
    def boom(*a, **k):
        raise FileNotFoundError("busctl")

    monkeypatch.setattr(notify.subprocess, "run", boom)
    assert notify.server_present() is False
    assert notify.send("T", "B") is False

    def hang(*a, **k):
        raise subprocess.TimeoutExpired("busctl", 5)

    monkeypatch.setattr(notify.subprocess, "run", hang)
    assert notify.server_present() is False


# ---------- Do Not Disturb, desktop by desktop ----------

def test_dnd_from_the_standard_property(desk):
    desk.inhibited = "b true\n"
    assert notify.do_not_disturb() == "on"
    desk.inhibited = "b false\n"
    assert notify.do_not_disturb() == "off"


def test_dnd_on_gnome_reads_the_banner_setting(desk, monkeypatch):
    desk.inhibited = None
    monkeypatch.setenv("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")
    for value, want in (("true", "off"), ("false", "on")):
        monkeypatch.setattr(notify.subprocess, "run", lambda *a, v=value, **k: done(0, v + "\n"))
        assert notify.do_not_disturb() == want


def test_the_gnome_setting_is_not_trusted_on_other_desktops(desk, monkeypatch):
    desk.inhibited = None
    monkeypatch.setenv("XDG_CURRENT_DESKTOP", "KDE")
    monkeypatch.setattr(notify.subprocess, "run", lambda *a, **k: pytest.fail("must not ask gsettings on KDE"))
    assert notify.do_not_disturb() == "unknown"


def test_dnd_is_unknown_when_nothing_can_tell(desk, monkeypatch):
    desk.inhibited = None
    monkeypatch.setenv("XDG_CURRENT_DESKTOP", "sway")
    assert notify.do_not_disturb() == "unknown"


# ---------- showing the newest event once ----------

def event(name, t=100):
    state_file.STATE_DIR.mkdir(parents=True, exist_ok=True)
    state_file.STATE_PATH.write_text('{"last_event": {"name": "%s", "time": %d, "detail": ""}}' % (name, t))


def test_a_new_problem_event_shows_one_banner_with_a_plain_sentence(desk):
    event("proxy-not-found")
    res = notify.run_pending()
    assert res["result"] == "shown"
    (call,) = sent(desk)
    assert "Proxy not running" in call and "Check that the proxy is running" in " ".join(call)
    assert call[call.index("urgency") + 2] == "2"


def test_the_same_event_is_never_shown_twice(desk):
    event("proxy-connected")
    assert notify.run_pending()["result"] == "shown"
    assert notify.run_pending()["result"] == "nothing-new"
    assert len(sent(desk)) == 1
    event("proxy-connected", t=101)
    assert notify.run_pending()["result"] == "shown"


def test_disconnecting_is_not_worth_a_banner(desk):
    event("proxy-disconnected")
    assert notify.run_pending()["result"] == "not-an-alert"
    assert sent(desk) == []


def test_alerts_turned_off_show_nothing_but_are_remembered(desk):
    event("proxy-not-found")
    assert notify.run_pending(alerts_on=False)["result"] == "off"
    assert notify.run_pending(alerts_on=True)["result"] == "nothing-new"  # no surprise banner after turning it on
    assert sent(desk) == []


def test_no_alert_program_is_reported_not_hidden(desk):
    desk.server = False
    event("proxy-not-found")
    assert notify.run_pending()["result"] == "no-server"
    assert sent(desk) == []


def test_a_refused_banner_is_a_failure_not_a_crash(desk):
    desk.accepts = False
    event("proxy-not-found")
    assert notify.run_pending()["result"] == "failed"


def test_dnd_is_reported_with_the_result(desk):
    desk.inhibited = "b true\n"
    event("proxy-not-found")
    assert notify.run_pending() == {"result": "shown", "do_not_disturb": "on"}


@pytest.mark.parametrize("content", ["", "not json", "[]", '{"last_event": 5}', '{"last_event": {"time": "x"}}'])
def test_a_missing_or_broken_state_shows_nothing(desk, content):
    state_file.STATE_DIR.mkdir(parents=True, exist_ok=True)
    state_file.STATE_PATH.write_text(content)
    assert notify.run_pending()["result"] == "nothing-new"


def test_the_test_alert_ignores_the_setting_and_reports_honestly(desk):
    res = notify.send_test()
    assert res["result"] == "shown" and len(sent(desk)) == 1
    desk.server = False
    assert notify.send_test() == {"result": "no-server"}


# ---------- plain words ----------

def test_every_result_has_a_plain_sentence():
    for res in ({"result": "shown"}, {"result": "shown", "do_not_disturb": "on"}, {"result": "no-server"},
                {"result": "failed"}, {"result": "off"}, {"result": "nothing-new"}):
        text = plain.describe_alert_result(res)
        assert text.endswith(".") and "D-Bus" not in text and "notification server" not in text.lower()
    assert "Do Not Disturb is on" in plain.describe_alert_result({"result": "shown", "do_not_disturb": "on"})
    assert "app still shows" in plain.describe_alert_result({"result": "no-server"})


# ---------- the command ----------

def test_notify_command_prints_a_plain_sentence(desk, capsys, tmp_path):
    event("proxy-not-found")
    assert cli.main(["--config", str(tmp_path / "none"), "notify"]) == 0
    assert "We sent the alert" in capsys.readouterr().out


def test_notify_command_respects_the_setting(desk, capsys, tmp_path):
    cfg = tmp_path / "config.env"
    Tun2SocksConfig(desktop_alerts="off").save(cfg)
    event("proxy-not-found")
    cli.main(["--config", str(cfg), "notify", "--json"])
    assert '"result": "off"' in capsys.readouterr().out and sent(desk) == []


def test_notify_test_flag_sends_a_test(desk, capsys):
    cli.main(["notify", "--test"])
    assert len(sent(desk)) == 1 and "test alert" in " ".join(sent(desk)[0])


def test_alert_setting_round_trips_and_is_checked(tmp_path):
    f = tmp_path / "c.env"
    Tun2SocksConfig(desktop_alerts="off").save(f)
    assert Tun2SocksConfig.load(f).desktop_alerts == "off"
    bad = Tun2SocksConfig(desktop_alerts="loud")
    assert any("DESKTOP_ALERTS" in e for e in bad.validate())
    assert bad.sanitized()[0].desktop_alerts == "on"


# ---------- the files and the wiring ----------

def test_recording_an_event_replaces_a_marker_file_the_watcher_follows(tmp_path, monkeypatch):
    monkeypatch.setattr(state_file, "STATE_DIR", tmp_path)
    monkeypatch.setattr(state_file, "STATE_PATH", tmp_path / "state.json")
    assert state_file.record_event("proxy-connected")
    assert (tmp_path / "last-event").read_text().strip() == "proxy-connected"
    assert not (tmp_path / "last-event.tmp").exists()
    state_file.record_health(["wlan0"])  # health refreshes must not touch the marker
    mtime = (tmp_path / "last-event").stat().st_mtime_ns
    state_file.record_health([])
    assert (tmp_path / "last-event").stat().st_mtime_ns == mtime


def test_user_units_watch_the_marker_and_run_the_command():
    path = (systemd_nm.RESOURCE_DIR / "smart-routing-notify.path").read_text()
    svc = (systemd_nm.RESOURCE_DIR / "smart-routing-notify.service").read_text()
    assert "PathChanged=/run/smart-routing/last-event" in path and "WantedBy=default.target" in path
    assert "Type=oneshot" in svc and "ExecStart=/usr/local/bin/smart-routing notify" in svc
    assert systemd_nm.ASSETS["notify_path"]["dst"].parent == systemd_nm.ASSETS["notify_service"]["dst"].parent
    assert str(systemd_nm.ASSETS["notify_path"]["dst"]).startswith("/usr/lib/systemd/user/")


def test_setup_turns_alerts_on_for_everyone_and_starts_them_for_the_owner(monkeypatch):
    ran = []
    monkeypatch.setattr(installer, "_run", lambda cmd, check=False: ran.append(cmd) or done())
    monkeypatch.setattr("smart_routing.config.user_name", lambda: "alex")
    (res,) = installer._enable_alerts(dry_run=False)
    assert res.status == "ok"
    assert ["systemctl", "--global", "enable", "smart-routing-notify.path"] in ran
    assert ["systemctl", "--machine", "alex@.host", "--user", "start", "smart-routing-notify.path"] in ran


def test_setup_says_alerts_start_later_when_the_session_is_not_reachable(monkeypatch):
    monkeypatch.setattr(installer, "_run", lambda cmd, check=False: done(1, "", "no session") if "--machine" in cmd else done())
    monkeypatch.setattr("smart_routing.config.user_name", lambda: "alex")
    (res,) = installer._enable_alerts(dry_run=False)
    assert res.status == "later" and "next time you log in" in res.detail


def test_setup_reports_a_failure_to_enable(monkeypatch):
    monkeypatch.setattr(installer, "_run", lambda cmd, check=False: done(1, "", "denied"))
    (res,) = installer._enable_alerts(dry_run=False)
    assert res.status == "failed" and "denied" in res.detail


def test_setup_preview_changes_nothing(monkeypatch):
    monkeypatch.setattr(installer, "_run", lambda *a, **k: pytest.fail("preview must not run anything"))
    (res,) = installer._enable_alerts(dry_run=True)
    assert res.status == "would-run"


def test_removal_turns_alerts_off(tmp_path, monkeypatch):
    import smart_routing.routing as routing

    unit = tmp_path / "smart-routing-notify.path"
    unit.write_text("x")
    ran = []
    monkeypatch.setattr(installer, "NOTIFY_FILES", [unit])
    monkeypatch.setattr(installer, "DAEMON_UNIT", tmp_path / "none")
    monkeypatch.setattr(installer, "OWNED_FILES", [unit])
    monkeypatch.setattr(installer, "OWNED_DIRS", [])
    monkeypatch.setattr(installer, "PHONE_HOOK", tmp_path / "none2")
    monkeypatch.setattr(installer, "SERVICE", tmp_path / "none3")
    monkeypatch.setattr(installer, "is_root", lambda: True)
    monkeypatch.setattr(installer.program_files, "INSTALL_ROOT", tmp_path / "lib")
    monkeypatch.setattr(installer.program_files, "HELPER_PATH", tmp_path / "libexec" / "helper")
    monkeypatch.setattr(installer, "_run", lambda cmd, check=False: ran.append(cmd) or done())
    monkeypatch.setattr(routing, "clear_all", lambda ip: {"ok": True})
    monkeypatch.setattr("smart_routing.config.user_name", lambda: "alex")
    res = installer.uninstall()
    assert ["systemctl", "--global", "disable", "smart-routing-notify.path"] in ran
    assert any(r["name"] == "alerts" and r["status"] == "stopped" for r in res["results"])
    assert not unit.exists()


# ---------- the hook only sends its own banner when the alert service is not set up ----------

def _hook_function(name):
    text = (systemd_nm.RESOURCE_DIR / "99-tun2socks.dispatcher").read_text()
    return re.search(rf"^{name}\(\) \{{.*?^\}}\n", text, re.S | re.M).group(0)


def _run_hook_banner(tmp_path, enabled: bool) -> str:
    bin_ = tmp_path / "bin"
    bin_.mkdir(exist_ok=True)
    (bin_ / "systemctl").write_text(f"#!/bin/sh\nexit {0 if enabled else 1}\n")
    (bin_ / "systemctl").chmod(0o755)
    log = tmp_path / "log"
    log.write_text("")
    script = (f'logger() {{ shift 2; echo "$*" >> "{log}"; }}\nLOG_TAG=t\nTARGET_USER=no_such_user_xyz\n'
              + _hook_function("notify_user") + 'notify_user "T" "M"\n')
    subprocess.run(["bash", "-c", script], check=True, env={"PATH": f"{bin_}:/usr/bin:/bin"})
    return log.read_text()


def test_hook_stays_quiet_when_the_alert_service_is_on(tmp_path):
    assert _run_hook_banner(tmp_path, enabled=True) == ""


def test_hook_falls_back_to_its_own_banner_when_it_is_not(tmp_path):
    assert "does not exist" in _run_hook_banner(tmp_path, enabled=False)
