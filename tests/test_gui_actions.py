"""GUI button tests. Qt runs headless and the password step (pkexec) is replaced,
so nothing touches the real system."""
import os
import pytest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
pytest.importorskip("PyQt6")

from PyQt6.QtWidgets import QApplication  # noqa: E402

from smart_routing_gui import app as gui  # noqa: E402


@pytest.fixture(scope="module")
def qapp():
    return QApplication.instance() or QApplication([])


@pytest.fixture
def win(qapp, monkeypatch):
    calls = []

    def fake_pkexec(args, timeout=120):
        calls.append(args)
        return 0, "ok", ""

    monkeypatch.setattr(gui, "pkexec", fake_pkexec)
    monkeypatch.setattr(gui.networks_mod, "saved_networks", lambda: [])  # no real nmcli in tests
    monkeypatch.setattr(gui.Main, "info", lambda self, m: None)
    monkeypatch.setattr(gui.Main, "err", lambda self, m: None)
    w = gui.Main()
    w.calls = calls
    return w


def _cli_tail(args):
    return args[args.index("smart_routing.cli") + 1:]


def test_first_run_button_opens_the_wizard(win, monkeypatch):
    monkeypatch.setattr(gui, "SETUP_MARKER", "/nonexistent/smart-multipath.sh")
    opened = []
    monkeypatch.setattr(gui.Main, "open_wizard", lambda self: opened.append(True))
    win.refresh_dashboard()
    assert win.home_headline.text() == "Not set up yet"
    assert win.home_button.text() == "Set up Smart Routing"
    assert win.home_table.isHidden() and win.home_hint.isHidden()
    assert win.power.isHidden()  # no main switch before setup
    win.home_button.click()
    assert opened == [True]


def test_turned_off_shows_its_own_state(win, monkeypatch):
    monkeypatch.setattr(gui, "SETUP_MARKER", __file__)
    data = dict(FAKE, enabled=False)
    win._update_home(data, ROWS)
    assert win.home_headline.text() == "Turned off" and win.home_button.text() == "Turn on"
    assert not win.power.isChecked() and win.power.text() == "Smart Routing is off"
    sharing = {win.home_table.item(r, 0).data(gui.Qt.ItemDataRole.UserRole): win.home_table.item(r, 2).text()
               for r in range(win.home_table.rowCount())}
    assert set(sharing.values()) == {"Paused"}
    assert all(win.home_table.cellWidget(r, gui.C_SHARE) is None for r in range(win.home_table.rowCount()))
    win.home_button.click()
    assert _cli_tail(win.calls[-1]) == ["on"]


def test_main_switch_off_asks_first(win, monkeypatch):
    monkeypatch.setattr(gui, "SETUP_MARKER", __file__)
    win._update_home(dict(FAKE, enabled=True), ROWS)
    before = len(win.calls)
    monkeypatch.setattr(gui.QMessageBox, "question", lambda *a, **k: gui.QMessageBox.StandardButton.No)
    win.power.setChecked(False)
    assert len(win.calls) == before and win.power.isChecked()  # said No: nothing happens
    monkeypatch.setattr(gui.QMessageBox, "question", lambda *a, **k: gui.QMessageBox.StandardButton.Yes)
    win.power.setChecked(False)
    assert _cli_tail(win.calls[-1]) == ["off"]


def test_advanced_menu_opens_pages_and_back_goes_home(win):
    assert win.stack.currentWidget() is win.home
    titles = [a.text() for a in win.adv_btn.menu().actions() if a.text()]
    assert titles[:4] == ["Connection details", "Settings: proxy and speed test", "Check and repair", "Activity"]
    assert "Run setup again" in titles
    win.adv_btn.menu().actions()[1].trigger()
    assert win.current_page() is win.config_tab and win.adv_title.text() == "Settings"
    win.nav.setCurrentRow(3)
    assert win.current_page() is win.logs_tab
    win.show_home()
    assert win.current_page() is win.home


def test_fix_button_runs_apply(win):
    win._home_action = "fix"
    win.home_button.click()
    assert _cli_tail(win.calls[-1]) == ["apply", "--json"]


def test_fix_ipv6_button(win):
    win.home_ipv6_btn.click()
    assert _cli_tail(win.calls[-1]) == ["ipv6", "fix"]


def test_share_dropdown_sets_share_with_one_command(win, monkeypatch):
    monkeypatch.setattr(gui, "SETUP_MARKER", __file__)
    win._update_home(FAKE, ROWS)
    t = win.home_table
    for r in range(t.rowCount()):
        if t.item(r, gui.C_NAME).data(gui.Qt.ItemDataRole.UserRole) == "enp5s0f3u1":
            box = t.cellWidget(r, gui.C_SHARE)
            break
    assert box is not None and box.currentData() == 1
    box.setCurrentIndex(box.findData(3))
    assert _cli_tail(win.calls[-1]) == ["shares", "enp5s0f3u1=3"]


def test_no_share_box_for_rows_that_cannot_share(win, monkeypatch):
    monkeypatch.setattr(gui, "SETUP_MARKER", __file__)
    win._update_home(FAKE, ROWS)
    t = win.home_table
    for r in range(t.rowCount()):
        name = t.item(r, gui.C_NAME).data(gui.Qt.ItemDataRole.UserRole)
        if name in ("wlan0", "eno1"):
            assert t.cellWidget(r, gui.C_SHARE) is None


def test_balance_by_speed_sends_all_shares_at_once(win, monkeypatch):
    win._pool = ["enp5s0f3u1", "tun0"]
    win._speed = {"enp5s0f3u1": {"ok": True, "mbps": 8.0}, "tun0": {"ok": True, "mbps": 0.4}}
    monkeypatch.setattr(gui.QMessageBox, "question", lambda *a, **k: gui.QMessageBox.StandardButton.Yes)
    win.balance_by_speed()
    assert _cli_tail(win.calls[-1]) == ["shares", "enp5s0f3u1=5", "tun0=1"]


def test_service_buttons(win):
    win.service_action("restart")
    assert _cli_tail(win.calls[-1]) == ["service", "restart"]


def test_headline_colour_follows_state(win):
    assert gui.state_color("Working, sharing 2 connections") == "#2e9e5b"
    assert gui.state_color("Needs attention") == "#c77f00"
    assert gui.state_color("Not sharing") == "#c77f00"
    assert gui.state_color("Not set up yet") == "#5b6470"


def test_privileged_commands_carry_the_package_folder(monkeypatch):
    """From a source folder, only `setup` may run as root from it. Everything else needs Setup first."""
    from smart_routing import program_files
    from smart_routing.privileges import package_root, with_package_path

    monkeypatch.setattr(program_files, "tree_is_trusted", lambda: False)
    monkeypatch.setattr(program_files, "helper_ready", lambda: False)
    monkeypatch.delenv("SMART_ROUTING_ALLOW_TREE", raising=False)
    argv = ["/usr/bin/python3", "-m", "smart_routing.cli", "setup", "--json"]
    out = with_package_path(argv)
    assert out[:2] == ["env", f"PYTHONPATH={package_root()}"]
    assert out[2:] == argv
    # Commands that are not ours are left alone.
    assert with_package_path(["bash", "-lc", "true"]) == ["bash", "-lc", "true"]


def test_gui_elevates_through_the_helper_when_setup_is_done(qapp, monkeypatch):
    from smart_routing import program_files

    seen = {}

    def fake_run_cmd(cmd, timeout=30):
        seen["cmd"] = cmd
        return 0, "", ""

    monkeypatch.setattr(program_files, "helper_ready", lambda: True)
    monkeypatch.setattr(gui, "run_cmd", fake_run_cmd)
    gui.pkexec(gui.cli_args("ipv6", "fix"))  # the real wrapper, not the stand-in
    assert seen["cmd"] == ["pkexec", str(program_files.HELPER_PATH), "ipv6", "fix"]


def test_gui_says_what_to_do_when_setup_is_missing(qapp, monkeypatch):
    from smart_routing import program_files

    monkeypatch.setattr(program_files, "tree_is_trusted", lambda: False)
    monkeypatch.setattr(program_files, "helper_ready", lambda: False)
    monkeypatch.delenv("SMART_ROUTING_ALLOW_TREE", raising=False)
    monkeypatch.setattr(gui, "run_cmd", lambda *a, **k: (_ for _ in ()).throw(AssertionError("must not run")))
    rc, out, err = gui.pkexec(gui.cli_args("shares", "eno1=2"))
    assert rc == 1 and "Set up" in err


# ---------- speed test, switches and the optional proxy ----------

FAKE = {
    "plan": {
        "uplinks": [{"name": "enp5s0f3u1"}, {"name": "tun0"}],
        "switched_off": ["eno1"],
        "tun_up": True,
        "proxy_underlying": "wlan0",
    },
    "default_routes": [{"metric": 10}],
    "config": {"tun_interface": "tun0"},
}
ROWS = [
    ["enp5s0f3u1", "UP", "", "10.0.0.1", "", ""],
    ["eno1", "UP", "", "10.1.0.1", "", ""],
    ["tun0", "UNKNOWN", "", "", "", ""],
    ["wlan0", "UP", "", "1.1.1.1", "", ""],
    ["docker0", "UP", "", "", "", ""],
]


def _cells(w):
    t = w.home_table
    return {t.item(r, 0).data(gui.Qt.ItemDataRole.UserRole): (t.item(r, 2).text(), t.item(r, 2).checkState() if t.item(r, 2).flags() & gui.Qt.ItemFlag.ItemIsUserCheckable else None)
            for r in range(t.rowCount())}


def test_home_table_shows_switches(win, monkeypatch):
    monkeypatch.setattr(gui, "SETUP_MARKER", __file__)  # pretend setup is done
    win._update_home(FAKE, ROWS)
    cells = _cells(win)
    assert "docker0" not in cells                      # no internet path, not listed
    assert cells["enp5s0f3u1"] == ("On", gui.Qt.CheckState.Checked)
    assert cells["eno1"] == ("Off", gui.Qt.CheckState.Unchecked)
    assert cells["wlan0"][1] is None and cells["wlan0"][0] == "Kept for proxy"


def test_untick_switches_connection_off(win, monkeypatch):
    monkeypatch.setattr(gui, "SETUP_MARKER", __file__)
    win._update_home(FAKE, ROWS)
    for r in range(win.home_table.rowCount()):
        if win.home_table.item(r, 0).data(gui.Qt.ItemDataRole.UserRole) == "enp5s0f3u1":
            win.home_table.item(r, 2).setCheckState(gui.Qt.CheckState.Unchecked)
            break
    assert _cli_tail(win.calls[-1]) == ["switch", "enp5s0f3u1", "off"]


def test_redraw_does_not_trigger_a_switch(win, monkeypatch):
    monkeypatch.setattr(gui, "SETUP_MARKER", __file__)
    before = len(win.calls)
    win._update_home(FAKE, ROWS)
    win._update_home(FAKE, ROWS)
    assert len(win.calls) == before


def test_speed_results_appear_in_the_table(win, monkeypatch):
    monkeypatch.setattr(gui, "SETUP_MARKER", __file__)
    win._speed["enp5s0f3u1"] = {"ok": True, "mbps": 42.0, "latency_ms": 9.0, "verdict": "Working"}
    win._speed["tun0"] = {"ok": False, "error": "Timed out.", "verdict": "No internet"}
    win._update_home(FAKE, ROWS)
    t = win.home_table
    speeds = {t.item(r, 0).data(gui.Qt.ItemDataRole.UserRole): t.item(r, 3).text() for r in range(t.rowCount())}
    assert "42.0 Mbps" in speeds["enp5s0f3u1"] and speeds["tun0"] == "No internet"


def test_speed_worker_tests_each_connection_then_together(qapp, monkeypatch):
    calls = []

    def fake_probe(iface, url, seconds):
        calls.append(iface)
        return {"iface": iface, "ok": True, "mbps": 10.0, "latency_ms": 5.0, "bytes": 1, "seconds": 1, "error": ""}

    monkeypatch.setattr(gui.speed_mod, "probe", fake_probe)
    monkeypatch.setattr(gui.speed_mod, "test_combined", lambda url, s: {"ok": True, "mbps": 19.0, "streams": 8, "error": ""})
    got = {}
    worker = gui.SpeedWorker(["a", "b"], "http://x/")
    worker.progress.connect(lambda n, r: got.setdefault(n, r))
    done = []
    worker.finished_all.connect(done.append)
    worker.run()  # run inline, no thread needed in the test
    assert calls == ["a", "b"] and set(got) == {"a", "b"}
    assert got["a"]["verdict"] == "Working" and done[0]["mbps"] == 19.0


def test_proxy_mode_controls_the_fields(win):
    win.cfg_mode.setCurrentIndex(win.cfg_mode.findData("auto"))
    assert not win.cfg_proxy_ip.isEnabled()
    win.cfg_mode.setCurrentIndex(win.cfg_mode.findData("manual"))
    assert win.cfg_proxy_ip.isEnabled()
    win.cfg_mode.setCurrentIndex(win.cfg_mode.findData("off"))
    assert not win.cfg_proxy_ip.isEnabled() and "ignored" in win.cfg_note.text()


def test_save_settings_as_user_keeps_extra_keys(win, monkeypatch, tmp_path):
    cfg_file = tmp_path / "config.env"
    cfg_file.write_text('PROXY_IP="1.2.3.4"\nMY_KEY="keepme"\n')
    monkeypatch.setattr(gui, "CONFIG_FILE", str(cfg_file))
    monkeypatch.setattr(gui, "WHITELIST_FILE", str(tmp_path / "wl.txt"))
    win.load_config_editor()
    win.cfg_mode.setCurrentIndex(win.cfg_mode.findData("off"))
    before = len(win.calls)
    win.save_config_editor()
    text = cfg_file.read_text()
    assert 'PROXY_MODE="off"' in text and 'MY_KEY="keepme"' in text and 'PROXY_IP="1.2.3.4"' in text
    assert len(win.calls) == before  # no password prompt for files in your own home


def test_bad_settings_are_refused(win, monkeypatch, tmp_path):
    cfg_file = tmp_path / "config.env"
    monkeypatch.setattr(gui, "CONFIG_FILE", str(cfg_file))
    win.load_config_editor()
    win.cfg_speed_url.setText("ftp://nope")
    win.save_config_editor()
    assert not cfg_file.exists()


def test_slow_connection_gets_a_plain_hint(win):
    win._speed = {"tun0": {"ok": True, "mbps": 0.2, "latency_ms": 2000, "verdict": "Slow"},
                  "enp5s0f3u1": {"ok": True, "mbps": 8.0, "latency_ms": 90, "verdict": "Working"}}
    win._on_speed_done({"ok": True, "mbps": 19.0, "streams": 8, "error": ""})
    text = win.home_speed_line.text()
    assert "All together: 19.0 Mbps" in text
    assert "Proxy tunnel is slow or not answering. You can untick it" in text


def test_remove_button_previews_then_asks(win, monkeypatch):
    shown = {}

    class FakeBox:
        class Icon: Warning = 0
        class ButtonRole: DestructiveRole = 0
        class StandardButton: Cancel = 0
        def __init__(self, *a): pass
        def setIcon(self, *a): pass
        def setWindowTitle(self, *a): pass
        def setText(self, t): shown["text"] = t
        def setDetailedText(self, t): shown["detail"] = t
        def addButton(self, *a):
            self.go = object() if len(a) == 2 else None
            if len(a) == 2:
                shown["go"] = self.go
            return self.go
        def exec(self): pass
        def clickedButton(self): return shown.get("answer")

    monkeypatch.setattr(gui, "QMessageBox", FakeBox)
    before = len(win.calls)
    win.remove_everything()                       # Cancel
    assert len(win.calls) == before and "normal internet" in shown["text"]
    assert "This will happen:" in shown["detail"]
    shown["answer"] = None
    def answer_remove(self):
        return shown["go"]
    monkeypatch.setattr(FakeBox, "clickedButton", answer_remove)
    win.remove_everything()
    assert _cli_tail(win.calls[-1]) == ["uninstall", "--json"]


def test_refresh_checks_in_process(win, monkeypatch):
    monkeypatch.setattr(gui, "verify_system", lambda *a, **k: {
        "ok": True,
        "checks": [{"name": "config valid", "ok": True, "detail": ""}],
    })
    win.refresh_checks()
    assert win.checks_table.rowCount() == 1
    assert "Proxy settings are valid" in win.checks_table.item(0, 0).text()


def test_detect_proxy_now_in_process(win, monkeypatch):
    # The real detect_proxy() returns a dict. A fake object here once hid a crash.
    found = {"type": "socks5", "ip": "192.168.1.50", "port": "8080", "tun_interface": "tun0"}
    monkeypatch.setattr(gui, "detect_proxy", lambda: found)
    win.detect_proxy_now()
    assert win.cfg_proxy_ip.text() == "192.168.1.50"
    assert win.cfg_proxy_port.text() == "8080"


def test_preview_apply_in_process(win, monkeypatch):
    monkeypatch.setattr(gui, "apply_current", lambda *a, **k: {
        "ok": True,
        "plan": {
            "uplinks": [{"name": "eno1", "weight": 2}],
            "warnings": [],
        },
    })
    win.preview_apply()


def test_export_diagnostics_in_process(win, monkeypatch, tmp_path):
    out_file = str(tmp_path / "diag.json")
    monkeypatch.setattr(gui.QFileDialog, "getSaveFileName", lambda *a, **k: (out_file, "JSON (*.json)"))
    monkeypatch.setattr(gui, "get_status_data", lambda *a, **k: {"status": "ok"})
    win.export_diagnostics()
    assert (tmp_path / "diag.json").exists()

