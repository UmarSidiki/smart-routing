"""Home shows phone problems even if no banner was seen. Settings can turn alerts and checks off."""
import os

import pytest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
pytest.importorskip("PyQt6")

from PyQt6.QtWidgets import QApplication, QLabel  # noqa: E402

from smart_routing_gui import app as gui  # noqa: E402

ROWS = [["eno1", "UP", "", "10.0.0.1", "", ""], ["wlan0", "UP", "", "192.168.1.1", "", ""]]


def data(**plan):
    base = {"uplinks": [{"name": "eno1"}, {"name": "wlan0"}], "switched_off": [], "warnings": []}
    if PAUSED in plan.get("warnings", []):
        base["unhealthy"] = ["wlan0"]   # the app reads who is paused from this list, not from the sentence
    base.update(plan)
    return {"plan": base, "default_routes": [{"metric": 10}], "config": {"tun_interface": "tun0"}}


@pytest.fixture(scope="module")
def qapp():
    return QApplication.instance() or QApplication([])


@pytest.fixture
def win(qapp, monkeypatch):
    msgs = {"info": [], "err": []}
    monkeypatch.setattr(gui, "pkexec", lambda args, timeout=120: (0, "ok", ""))
    monkeypatch.setattr(gui.networks_mod, "saved_networks", lambda: [])  # no real nmcli in tests
    monkeypatch.setattr(gui.Main, "info", lambda self, m: msgs["info"].append(m))
    monkeypatch.setattr(gui.Main, "err", lambda self, m: msgs["err"].append(m))
    monkeypatch.setattr(gui, "SETUP_MARKER", __file__)
    w = gui.Main()
    w.msgs = msgs
    return w


# ---------- a paused connection is news, not a fault ----------

PAUSED = "Wi-Fi has no internet right now, so it is paused."  # what discovery writes for wlan0


def test_a_paused_connection_does_not_turn_the_headline_into_a_problem():
    headline, detail, button, action = gui.summarize_health(data(warnings=[PAUSED]), True)
    assert headline.startswith("Working") and action == "none" and button == ""
    assert PAUSED in detail and "comes back by itself" in detail


def test_a_real_warning_still_wins_over_a_pause():
    headline, detail, _b, action = gui.summarize_health(data(warnings=[PAUSED, "Something else is wrong."]), True)
    assert headline == "Needs attention" and detail == "Something else is wrong." and action == "fix"


def test_a_paused_connection_with_one_left_still_reads_as_working():
    d = data(uplinks=[{"name": "eno1"}], warnings=[PAUSED])
    headline, detail, _b, _a = gui.summarize_health(d, True)
    assert headline == "Working, with one connection" and "paused" in detail


def test_no_pause_means_the_usual_sentences():
    assert "spread across" in gui.summarize_health(data(), True)[1]


# ---------- the phone event line on Home ----------

def event(name):
    d = data()
    d["last_event"] = {"name": name, "time": 1, "detail": ""}
    return d


@pytest.mark.parametrize("name", ["proxy-not-found", "proxy-no-gateway"])
def test_phone_problems_show_on_home_in_plain_words(win, name):
    win._update_home(event(name), ROWS)
    assert not win.home_event.isHidden()
    text = win.home_event.text()
    assert text.endswith(".") and "tun2socks" not in text and "gateway" not in text.lower()


@pytest.mark.parametrize("name", ["proxy-connected", "proxy-disconnected"])
def test_good_news_does_not_take_up_space_on_home(win, name):
    win._update_home(event(name), ROWS)
    assert win.home_event.isHidden()


def test_no_event_means_no_line(win):
    win._update_home(data(), ROWS)
    assert win.home_event.isHidden()


def test_a_newer_good_event_clears_the_problem_line(win):
    win._update_home(event("proxy-not-found"), ROWS)
    assert not win.home_event.isHidden()
    win._update_home(event("proxy-connected"), ROWS)
    assert win.home_event.isHidden()


def test_nothing_is_shown_before_setup(win, monkeypatch):
    monkeypatch.setattr(gui, "SETUP_MARKER", "/nonexistent")
    win._update_home(event("proxy-not-found"), ROWS)
    assert win.home_event.isHidden()


# ---------- settings ----------

@pytest.fixture
def files(monkeypatch, tmp_path):
    monkeypatch.setattr(gui, "CONFIG_FILE", str(tmp_path / "config.env"))
    monkeypatch.setattr(gui, "WHITELIST_FILE", str(tmp_path / "wl.txt"))
    return tmp_path / "config.env"


def test_alerts_and_checks_start_on(win, files):
    win.load_config_editor()
    assert win.cfg_alerts.isChecked() and win.cfg_health.isChecked()


def test_turning_them_off_is_saved_and_read_back(win, files):
    win.load_config_editor()
    win.cfg_alerts.setChecked(False)
    win.cfg_health.setChecked(False)
    win.save_config_editor()
    text = files.read_text()
    assert 'DESKTOP_ALERTS="off"' in text and 'HEALTH_CHECK="off"' in text
    win.cfg_alerts.setChecked(True)
    win.cfg_health.setChecked(True)
    win.load_config_editor()
    assert not win.cfg_alerts.isChecked() and not win.cfg_health.isChecked()


def test_custom_check_addresses_survive_saving_in_settings(win, files):
    files.write_text('HEALTH_TARGETS="9.9.9.9:443"\n')
    win.load_config_editor()
    win.save_config_editor()
    assert 'HEALTH_TARGETS="9.9.9.9:443"' in files.read_text()


def test_the_privacy_note_is_honest_and_plain(win):
    notes = [w.text() for w in win.config_tab.findChildren(QLabel) if "public addresses" in w.text()]
    assert len(notes) == 1
    note = notes[0]
    assert "1.1.1.1" in note and "8.8.8.8" in note and "sends no data" in note and "15 seconds" in note


# ---------- the test button ----------

def test_the_test_button_says_what_happened(win, monkeypatch):
    monkeypatch.setattr(gui.notify_mod, "send_test", lambda: {"result": "no-server"})
    win.send_test_alert()
    assert "no alert program running" in win.msgs["info"][-1]
    monkeypatch.setattr(gui.notify_mod, "send_test", lambda: {"result": "shown", "do_not_disturb": "on"})
    win.send_test_alert()
    assert "Do Not Disturb is on" in win.msgs["info"][-1]


def test_a_broken_alert_system_never_crashes_the_app(win, monkeypatch):
    def boom():
        raise RuntimeError("bus exploded")

    monkeypatch.setattr(gui.notify_mod, "send_test", boom)
    win.send_test_alert()
    assert win.msgs["err"] and "bus exploded" in win.msgs["err"][-1]


def test_the_test_button_needs_no_password(win, monkeypatch):
    calls = []
    monkeypatch.setattr(gui, "pkexec", lambda *a, **k: calls.append(a) or (0, "", ""))
    monkeypatch.setattr(gui.notify_mod, "send_test", lambda: {"result": "shown"})
    win.send_test_alert()
    assert calls == []


def test_the_app_reads_who_is_paused_from_the_data_not_from_a_sentence():
    # No warning text at all: the list alone is enough, so rewording a sentence cannot break the app.
    headline, detail, _b, action = gui.summarize_health(data(unhealthy=["wlan0"]), True)
    assert headline.startswith("Working") and action == "none"
    assert "Wi-Fi has no internet right now" in detail and "comes back by itself" in detail


def test_discovery_and_the_app_use_the_same_sentence():
    from smart_routing import plain

    assert plain.paused_sentence("Wi-Fi") == PAUSED
