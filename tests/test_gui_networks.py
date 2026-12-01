"""Settings: pick the proxy's networks from a list instead of typing names."""
import os

import pytest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
pytest.importorskip("PyQt6")

from PyQt6.QtCore import Qt  # noqa: E402
from PyQt6.QtWidgets import QApplication  # noqa: E402

from smart_routing_gui import app as gui  # noqa: E402

SAVED = [
    {"name": "Home Wi-Fi", "kind": "Wi-Fi", "device": "wlan0", "active": True},
    {"name": "Wired connection 2", "kind": "Cable", "device": "enp5s0f3u1i1", "active": True},
    {"name": "Google Pixel 8", "kind": "Wi-Fi", "device": "", "active": False},
]


@pytest.fixture(scope="module")
def qapp():
    return QApplication.instance() or QApplication([])


@pytest.fixture
def win(qapp, monkeypatch, tmp_path):
    msgs = []
    monkeypatch.setattr(gui, "pkexec", lambda args, timeout=120: (0, "ok", ""))
    monkeypatch.setattr(gui.Main, "info", lambda self, m: msgs.append(m))
    monkeypatch.setattr(gui.Main, "err", lambda self, m: msgs.append("ERR " + m))
    monkeypatch.setattr(gui.networks_mod, "saved_networks", lambda: [dict(n) for n in SAVED])
    monkeypatch.setattr(gui, "CONFIG_FILE", str(tmp_path / "config.env"))
    monkeypatch.setattr(gui, "WHITELIST_FILE", str(tmp_path / "wl.txt"))
    w = gui.Main()
    w.msgs = msgs
    w.wl = tmp_path / "wl.txt"
    return w


def rows(w):
    out = []
    for i in range(w.net_list.count()):
        it = w.net_list.item(i)
        out.append((it.data(Qt.ItemDataRole.UserRole), it.text(), it.checkState() == Qt.CheckState.Checked))
    return out


def test_the_text_box_is_gone_and_networks_are_listed(win):
    assert not hasattr(win, "whitelist_edit")
    win.load_config_editor()
    assert [r[0] for r in rows(win)] == ["Home Wi-Fi", "Wired connection 2", "Google Pixel 8"]


def test_each_row_says_what_kind_of_network_it_is_and_if_it_is_connected(win):
    win.load_config_editor()
    text = {name: t for name, t, _c in rows(win)}
    assert "Wi-Fi, connected now" in text["Home Wi-Fi"]
    assert "Cable, connected now" in text["Wired connection 2"]
    assert text["Google Pixel 8"].endswith("(Wi-Fi)")


def test_the_networks_already_on_the_list_are_ticked(win):
    win.wl.write_text("Google Pixel 8\nWired connection 2\n")
    win.load_config_editor()
    assert {n for n, _t, c in rows(win) if c} == {"Google Pixel 8", "Wired connection 2"}


def test_a_name_the_list_has_but_this_computer_does_not_is_kept_not_lost(win):
    win.wl.write_text("Old Hotel Wi-Fi\nGoogle Pixel 8\n")
    win.load_config_editor()
    by = {n: (t, c) for n, t, c in rows(win)}
    assert by["Old Hotel Wi-Fi"][1] and "not saved on this computer" in by["Old Hotel Wi-Fi"][0]
    win.save_config_editor()
    assert set(win.wl.read_text().split("\n")) - {""} == {"Old Hotel Wi-Fi", "Google Pixel 8"}


def test_saving_writes_exactly_the_ticked_networks(win):
    win.load_config_editor()
    win.net_list.item(1).setCheckState(Qt.CheckState.Checked)   # Wired connection 2
    win.save_config_editor()
    assert win.wl.read_text() == "Wired connection 2\n"
    win.net_list.item(1).setCheckState(Qt.CheckState.Unchecked)
    win.save_config_editor()
    assert win.wl.read_text() == ""


def test_other_settings_still_save_next_to_the_networks(win):
    win.load_config_editor()
    win.net_list.item(0).setCheckState(Qt.CheckState.Checked)
    win.cfg_alerts.setChecked(False)
    win.save_config_editor()
    assert 'DESKTOP_ALERTS="off"' in open(gui.CONFIG_FILE).read()
    assert win.wl.read_text() == "Home Wi-Fi\n"


def test_a_network_can_be_added_by_name_for_the_rare_unlisted_case(win):
    win.load_config_editor()
    win.net_other.setText("  Friend's Hotspot ")
    win._add_other_network()
    assert ("Friend's Hotspot", True) in [(n, c) for n, _t, c in rows(win)]
    assert win.net_other.text() == ""
    win._add_other_network()   # empty input does nothing
    assert len(rows(win)) == 4
    win.save_config_editor()
    assert "Friend's Hotspot" in win.wl.read_text()


def test_adding_a_name_that_is_listed_just_ticks_it(win):
    win.load_config_editor()
    win.net_other.setText("Google Pixel 8")
    win._add_other_network()
    assert len(rows(win)) == 3 and [n for n, _t, c in rows(win) if c] == ["Google Pixel 8"]


def test_without_networkmanager_the_list_says_so_and_adding_still_works(win, monkeypatch):
    monkeypatch.setattr(gui.networks_mod, "saved_networks", lambda: [])
    win.load_config_editor()
    assert rows(win) == [] and "NetworkManager" in win.net_note.text()
    win.net_other.setText("Home")
    win._add_other_network()
    assert [n for n, _t, c in rows(win) if c] == ["Home"]


# ---------- the scan ----------

class FakeScan:
    """Stands in for the background thread and answers at once."""
    found = []
    ports = None

    def __init__(self, ports, parent=None):
        FakeScan.ports = ports
        self.done = type("S", (), {"connect": lambda s, fn: setattr(self, "fn", fn)})()

    def start(self):
        self.fn(list(FakeScan.found))


@pytest.fixture
def scan(monkeypatch):
    monkeypatch.setattr(gui, "ProxyScanWorker", FakeScan)
    FakeScan.found, FakeScan.ports = [], None
    return FakeScan


def test_the_scan_ticks_the_network_that_answers_and_says_what_to_do_next(win, scan):
    scan.found = [{"name": "Wired connection 2", "device": "enp5s0f3u1i1", "address": "192.168.42.129", "port": 1080}]
    win.load_config_editor()
    win.scan_for_proxy()
    assert [n for n, _t, c in rows(win) if c] == ["Wired connection 2"]
    assert win.wl.exists() is False   # ticking is not saving: the person decides
    msg = win.msgs[-1]
    assert "192.168.42.129" in msg and "1080" in msg and "Press Save" in msg and "trust" in msg
    assert win.scan_btn.isEnabled()


def test_the_scan_never_saves_or_starts_anything_by_itself(win, scan):
    scan.found = [{"name": "Wired connection 2", "device": "d", "address": "10.0.0.1", "port": 1080}]
    win.load_config_editor()
    calls = []
    win.calls = calls
    win.scan_for_proxy()
    assert not win.wl.exists() and calls == []


def test_when_nothing_answers_it_says_so_in_plain_words(win, scan):
    win.load_config_editor()
    win.scan_for_proxy()
    assert "No proxy answered" in win.msgs[-1] and "running" in win.msgs[-1]
    assert [c for _n, _t, c in rows(win) if c] == []
    assert win.scan_btn.isEnabled()


def test_the_scan_uses_the_port_from_settings_and_the_usual_one(win, scan):
    win.load_config_editor()
    win.cfg_proxy_port.setText("8080")
    win.scan_for_proxy()
    assert scan.ports == [8080, 1080]
    win.cfg_proxy_port.setText("1080")
    win.scan_for_proxy()
    assert scan.ports == [1080]
    win.cfg_proxy_port.setText("junk")
    win.scan_for_proxy()
    assert scan.ports == [1080]


def test_a_found_network_that_is_not_in_the_list_is_added(win, scan):
    scan.found = [{"name": "Brand New Net", "device": "wlan1", "address": "10.1.1.1", "port": 1080}]
    win.load_config_editor()
    win.scan_for_proxy()
    assert ("Brand New Net", True) in [(n, c) for n, _t, c in rows(win)]


def test_the_scan_is_off_the_main_thread():
    import inspect

    from PyQt6.QtCore import QThread

    assert issubclass(gui.ProxyScanWorker, QThread)
    assert "start()" in inspect.getsource(gui.Main.scan_for_proxy)   # never calls run() directly


def test_a_scan_that_crashes_reports_nothing_found_instead_of_hanging(win, monkeypatch):
    got = []
    worker = gui.ProxyScanWorker([1080])
    worker.done.connect(got.append)
    monkeypatch.setattr(gui.networks_mod, "find_proxies", lambda ports: (_ for _ in ()).throw(RuntimeError("boom")))
    worker.run()
    assert got == [[]]
