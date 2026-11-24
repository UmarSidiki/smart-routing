import json
import os

import pytest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
pytest.importorskip("PyQt6")

from PyQt6.QtWidgets import QApplication  # noqa: E402

from smart_routing_gui import wizard  # noqa: E402

CHECK = json.dumps({"dependencies": [
    {"name": "ip", "ok": True}, {"name": "pkexec", "ok": False},
    {"name": "tun2socks", "ok": False, "optional": True}]})


@pytest.fixture(scope="module")
def qapp():
    return QApplication.instance() or QApplication([])


@pytest.fixture
def wiz(qapp, tmp_path, monkeypatch):
    monkeypatch.setattr(wizard, "DEFAULT_CONFIG_FILE", str(tmp_path / "config.env"))
    return wizard.SetupWizard(check_json=CHECK)


def test_setup_command_per_answer():
    assert wizard.setup_args(wizard.PHONE_NO)[-1] == "--no-phone"
    assert "--no-phone" not in wizard.setup_args(wizard.PHONE_YES)
    assert "--install-deps" in wizard.setup_args(wizard.PHONE_UNSURE)
    assert wizard.proxy_mode_for(wizard.PHONE_NO) == "off"
    assert wizard.proxy_mode_for(wizard.PHONE_UNSURE) == "auto"


def test_terminal_command_shapes(monkeypatch):
    monkeypatch.setattr(wizard.shutil, "which", lambda t: "/usr/bin/" + t if t == "konsole" else None)
    cmd = wizard.terminal_command("paru -S tun2socks-bin")
    assert cmd[:3] == ["konsole", "-e", "bash"] and "paru -S tun2socks-bin" in cmd[-1]
    monkeypatch.setattr(wizard.shutil, "which", lambda t: None)
    assert wizard.terminal_command("x") is None


def test_pages_and_buttons(wiz):
    assert wiz.stack.currentIndex() == 0 and not wiz.back_btn.isVisible()
    wiz._next()
    assert "Will be installed</span>: pkexec" in wiz.system_list.text()
    assert "Optional</span>: tun2socks" in wiz.system_list.text()
    wiz._next()
    assert wiz.phone_choice() == wizard.PHONE_UNSURE
    wiz._next()
    assert wiz.stack.currentIndex() == 3 and not wiz.next_btn.isEnabled()  # must install first


def test_phone_yes_offers_tun2socks_when_missing(wiz, monkeypatch):
    monkeypatch.setattr(wizard, "aur_helper", lambda: "paru")
    wiz.go(1)
    wiz.go(2)
    [b for b in wiz.phone_group.buttons() if b.property("key") == wizard.PHONE_YES][0].setChecked(True)
    assert "tun2socks" in wiz.t2s_btn.text() and not wiz.t2s_btn.isHidden()
    monkeypatch.setattr(wizard, "aur_helper", lambda: None)
    wiz._phone_changed()
    assert wiz.t2s_btn.isHidden() and "tun2socks-bin" in wiz.phone_note.text()


def test_install_success_and_failure(wiz, monkeypatch, tmp_path):
    class FakeRunner:
        def __init__(self, args, parent=None):
            self.args = args
            from types import SimpleNamespace
            self.done = SimpleNamespace(connect=lambda f: setattr(self, "cb", f))
            self.finished = SimpleNamespace(connect=lambda f: None)

        def deleteLater(self):
            pass

        def start(self):
            self.cb(*RESULT)

    monkeypatch.setattr(wizard, "SetupRunner", FakeRunner)
    wiz.go(2)
    [b for b in wiz.phone_group.buttons() if b.property("key") == wizard.PHONE_NO][0].setChecked(True)
    wiz.go(3)

    RESULT = (126, "", "Request dismissed")
    wiz.run_install()
    assert "password prompt was closed" in wiz.install_out.text()
    assert wiz.install_btn.text() == "Try again" and not wiz.next_btn.isEnabled()
    assert (tmp_path / "config.env").read_text().count('PROXY_MODE="off"') == 1
    assert wiz.ran_args[-1] == "--no-phone"

    RESULT = (0, json.dumps({"ok": True, "results": [{"name": "sysctl", "status": "installed"}]}), "")
    wiz.run_install()
    assert wiz.setup_ok and wiz.stack.currentIndex() == 4 and wiz.next_btn.text() == "Finish"
    got = []
    wiz.finished_setup.connect(got.append)
    wiz._next()
    assert got == [True]
