"""First-run setup wizard.

Five screens: Welcome, Your system, Proxy, Install, Done.
It asks a new user one question at most, and needs the password once.
"""
from __future__ import annotations

import json
import shutil
import subprocess
import sys

from PyQt6.QtCore import QThread, Qt, pyqtSignal
from PyQt6.QtGui import QFont, QGuiApplication
from PyQt6.QtWidgets import (
    QButtonGroup,
    QDialog,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QRadioButton,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from smart_routing.config import DEFAULT_CONFIG_FILE, Tun2SocksConfig
from smart_routing.discovery import is_candidate_iface
from smart_routing.names import friendly_name
from smart_routing.plain import describe_setup
from smart_routing.privileges import with_package_path

GREEN, AMBER, RED, GREY = "#2e9e5b", "#c77f00", "#c0392b", "#5b6470"
TUN2SOCKS_PACKAGE = "tun2socks-bin"
TERMINALS = ["konsole", "gnome-terminal", "kgx", "xfce4-terminal", "alacritty", "kitty", "foot", "xterm"]

PHONE_YES, PHONE_NO, PHONE_UNSURE = "yes", "no", "unsure"


def setup_args(phone: str) -> list[str]:
    """The setup command the Install screen runs (before pkexec)."""
    args = [sys.executable, "-m", "smart_routing.cli", "setup", "--json", "--install-deps"]
    if phone == PHONE_NO:
        args.append("--no-phone")
    return args


def proxy_mode_for(phone: str) -> str:
    """Yes and Not sure both use Automatic: it only acts when a proxy is really running."""
    return "off" if phone == PHONE_NO else "auto"


def aur_helper() -> str | None:
    for h in ("paru", "yay"):
        if shutil.which(h):
            return h
    return None


def terminal_command(cmd: str) -> list[str] | None:
    """A command line that opens a terminal window running `cmd`, so the user sees and approves it."""
    wrapped = f"{cmd}; echo; read -rp 'Done. Press Enter to close this window.'"
    for t in TERMINALS:
        if not shutil.which(t):
            continue
        if t == "gnome-terminal":
            return [t, "--", "bash", "-c", wrapped]
        if t == "kgx":
            return [t, "-e", f"bash -c \"{wrapped}\""]
        return [t, "-e", "bash", "-c", wrapped]
    return None


def detected_connections() -> list[tuple[str, str]]:
    """(readable name, status) for each adapter that looks like an internet connection."""
    try:
        links = json.loads(subprocess.run(["ip", "-j", "link"], capture_output=True, text=True, timeout=5).stdout or "[]")
    except Exception:
        links = []
    out = []
    for l in links:
        n = l.get("ifname", "")
        if not is_candidate_iface(n):
            continue
        state = "connected" if l.get("operstate") in ("UP", "UNKNOWN") else "not connected"
        out.append((friendly_name(n), state))
    return out


class SetupRunner(QThread):
    done = pyqtSignal(int, str, str)

    def __init__(self, args: list[str], parent=None):
        super().__init__(parent)
        self.args = args

    def run(self):
        try:
            p = subprocess.run(["pkexec"] + with_package_path(self.args), capture_output=True, text=True, timeout=900)
            self.done.emit(p.returncode, p.stdout, p.stderr)
        except Exception as e:
            self.done.emit(1, "", str(e))


def _title(text: str) -> QLabel:
    lab = QLabel(text)
    f = QFont(); f.setPointSize(20); f.setBold(True)
    lab.setFont(f)
    return lab


def _text(text: str, grey: bool = False) -> QLabel:
    lab = QLabel(text)
    lab.setWordWrap(True)
    lab.setTextFormat(Qt.TextFormat.RichText)
    if grey:
        lab.setStyleSheet(f"color: {GREY};")
    return lab


class SetupWizard(QDialog):
    """Emits `finished_setup(test_speed)` when the user presses Finish after a good setup."""

    finished_setup = pyqtSignal(bool)

    def __init__(self, parent=None, check_json: str | None = None):
        super().__init__(parent)
        self.setWindowTitle("Set up Smart Routing")
        self.setModal(True)
        self.resize(640, 480)
        self._check_json = check_json
        self._runner = None
        self.setup_ok = False
        self.ran_args: list[str] | None = None

        lay = QVBoxLayout(self)
        lay.setContentsMargins(24, 20, 24, 16)
        self.steps = QLabel("")
        self.steps.setStyleSheet(f"color: {GREY};")
        lay.addWidget(self.steps)
        self.stack = QStackedWidget()
        lay.addWidget(self.stack, 1)

        nav = QHBoxLayout()
        self.cancel_btn = QPushButton("Cancel")
        self.cancel_btn.clicked.connect(self.reject)
        nav.addWidget(self.cancel_btn)
        nav.addStretch(1)
        self.back_btn = QPushButton("Back")
        self.back_btn.clicked.connect(lambda: self.go(self.stack.currentIndex() - 1))
        nav.addWidget(self.back_btn)
        self.next_btn = QPushButton("Next")
        self.next_btn.setDefault(True)
        self.next_btn.clicked.connect(self._next)
        nav.addWidget(self.next_btn)
        lay.addLayout(nav)

        self._page_welcome()
        self._page_system()
        self._page_phone()
        self._page_install()
        self._page_done()
        self.go(0)

    # ---------------------------------------------------------- pages
    def _page(self) -> QVBoxLayout:
        w = QWidget()
        v = QVBoxLayout(w)
        v.setSpacing(12)
        self.stack.addWidget(w)
        return v

    def _page_welcome(self):
        v = self._page()
        v.addWidget(_title("Welcome to Smart Routing"))
        v.addWidget(_text("Smart Routing uses all your internet connections at once: Ethernet, Wi-Fi and phones. "
                          "You get more total speed, and if one connection drops, the others keep going."))
        conns = detected_connections()
        if conns:
            items = "".join(f"<li><b>{n}</b>: {s}</li>" for n, s in conns)
            v.addWidget(_text(f"Connections found on this computer:<ul>{items}</ul>"))
        else:
            v.addWidget(_text("No connections found yet. You can plug them in later.", grey=True))
        v.addWidget(_text("Setup takes about a minute and asks for your password once.", grey=True))
        v.addStretch(1)

    def _page_system(self):
        v = self._page()
        v.addWidget(_title("Your system"))
        v.addWidget(_text("Smart Routing needs a few standard programs. Anything missing will be installed for you."))
        self.system_list = _text("")
        v.addWidget(self.system_list)
        v.addStretch(1)

    def _fill_system(self):
        out = self._check_json
        if out is None:
            p = subprocess.run([sys.executable, "-m", "smart_routing.cli", "check", "--json"], capture_output=True, text=True, timeout=60)
            out = p.stdout
        try:
            deps = json.loads(out).get("dependencies", [])
        except Exception:
            deps = []
        rows = []
        for d in deps:
            if d.get("ok"):
                rows.append(f"<span style='color:{GREEN}'>✓ Ready</span>: {d['name']}")
            elif d.get("optional"):
                rows.append(f"<span style='color:{GREY}'>– Optional</span>: {d['name']} (only for a proxy)")
            else:
                rows.append(f"<span style='color:{AMBER}'>↓ Will be installed</span>: {d['name']}")
        self.system_list.setText("<br>".join(rows) or "Could not check. Setup will still try.")
        self.tun2socks_missing = any(d["name"] == "tun2socks" and not d.get("ok") for d in deps)

    def _page_phone(self):
        v = self._page()
        v.addWidget(_title("Proxy"))
        v.addWidget(_text("Do you use a proxy to reach the internet? It can be a phone that shares its mobile data through a proxy app (for example Easy Proxy), another computer, or a server."))
        self.phone_group = QButtonGroup(self)
        for key, label in [
            (PHONE_YES, "Yes"),
            (PHONE_NO, "No, I only use cables, Wi-Fi or USB tethering"),
            (PHONE_UNSURE, "Not sure (Smart Routing will notice one if it is running)"),
        ]:
            rb = QRadioButton(label)
            rb.setProperty("key", key)
            self.phone_group.addButton(rb)
            v.addWidget(rb)
            if key == PHONE_UNSURE:
                rb.setChecked(True)
        self.phone_group.buttonToggled.connect(lambda *_: self._phone_changed())
        self.phone_note = _text("", grey=True)
        v.addWidget(self.phone_note)
        self.t2s_btn = QPushButton("")
        self.t2s_btn.clicked.connect(self.install_tun2socks)
        self.t2s_btn.hide()
        v.addWidget(self.t2s_btn, 0, Qt.AlignmentFlag.AlignLeft)
        v.addStretch(1)

    def phone_choice(self) -> str:
        b = self.phone_group.checkedButton()
        return b.property("key") if b else PHONE_UNSURE

    def _phone_changed(self):
        choice = self.phone_choice()
        self.t2s_btn.hide()
        if choice == PHONE_YES and getattr(self, "tun2socks_missing", False):
            helper = aur_helper()
            if helper:
                self.t2s_btn.setText(f"Install tun2socks (opens a terminal with {helper})")
                self.t2s_btn.show()
                self.phone_note.setText("The proxy needs a program called tun2socks. "
                                        "You can install it now, or later. Setup works either way.")
            else:
                self.phone_note.setText(
                    "The proxy needs a program called tun2socks, from the Arch User Repository (AUR). "
                    f"Install the package <b>{TUN2SOCKS_PACKAGE}</b> with your AUR helper, then run setup again. "
                    "You can carry on now: your other connections work without it.")
        elif choice == PHONE_NO:
            self.phone_note.setText("Smart Routing will skip the proxy files. You can change this later in Settings.")
        else:
            self.phone_note.setText("")

    def install_tun2socks(self):
        helper = aur_helper()
        cmd = terminal_command(f"{helper} -S --needed {TUN2SOCKS_PACKAGE}") if helper else None
        if not cmd:
            self.phone_note.setText(f"No terminal app found. Run this yourself: {helper} -S {TUN2SOCKS_PACKAGE}")
            return
        subprocess.Popen(cmd, start_new_session=True)
        self.phone_note.setText("A terminal window opened. Follow it, then come back here and press Next.")

    def _page_install(self):
        v = self._page()
        v.addWidget(_title("Install"))
        v.addWidget(_text("Smart Routing will install its files, change two network settings for sharing, "
                          "and start combining your connections. Any system file it replaces is backed up first."))
        self.install_btn = QPushButton("Set up now (asks for your password once)")
        self.install_btn.setMinimumHeight(44)
        self.install_btn.setStyleSheet(f"QPushButton {{ background:{GREEN}; color:white; font-weight:bold; border:none; border-radius:8px; padding:8px; }}")
        self.install_btn.clicked.connect(self.run_install)
        v.addWidget(self.install_btn)
        self.install_out = _text("")
        self.install_out.setTextFormat(Qt.TextFormat.PlainText)
        self.install_out.setTextInteractionFlags(Qt.TextInteractionFlag.TextSelectableByMouse)
        v.addWidget(self.install_out, 1)
        self.copy_btn = QPushButton("Copy details")
        self.copy_btn.clicked.connect(lambda: QGuiApplication.clipboard().setText(self._raw))
        self.copy_btn.hide()
        v.addWidget(self.copy_btn, 0, Qt.AlignmentFlag.AlignLeft)
        self._raw = ""

    def run_install(self):
        choice = self.phone_choice()
        # Your own settings file: written as you, no password needed.
        try:
            cfg = Tun2SocksConfig.load(DEFAULT_CONFIG_FILE)
            cfg.proxy_mode = proxy_mode_for(choice)
            cfg.save(DEFAULT_CONFIG_FILE)
        except OSError:
            pass  # setup creates it if it cannot be written here
        self.ran_args = setup_args(choice)
        self.install_btn.setEnabled(False)
        self.install_btn.setText("Setting up... (enter your password if asked)")
        self.back_btn.setEnabled(False)
        self.copy_btn.hide()
        self._runner = SetupRunner(self.ran_args, self)
        self._runner.done.connect(self._install_done)
        self._runner.finished.connect(self._runner.deleteLater)
        self._runner.start()

    def _install_done(self, rc: int, out: str, err: str):
        self._runner = None
        self._raw = (out or "") + ("\n" + err if err else "")
        try:
            res = json.loads(out)
            text = describe_setup(res)
            ok = bool(res.get("ok")) and rc == 0
        except Exception:
            ok = False
            text = "Setup did not run." if rc in (126, 127) else "Setup did not finish."
            if "dismissed" in (err or "").lower() or rc == 126:
                text = "The password prompt was closed, so nothing was changed."
            elif err.strip():
                text += "\n\n" + err.strip()[:600]
        self.setup_ok = ok
        self.install_out.setText(text)
        self.install_out.setStyleSheet(f"color: {GREEN if ok else RED};" if not ok else "")
        self.back_btn.setEnabled(True)
        if ok:
            self.install_btn.setText("Done")
            self.next_btn.setEnabled(True)
            self.go(4)
        else:
            self.install_btn.setEnabled(True)
            self.install_btn.setText("Try again")
            self.copy_btn.show()

    def _page_done(self):
        v = self._page()
        self.done_title = _title("All set")
        v.addWidget(self.done_title)
        self.done_text = _text("Smart Routing is running. It adjusts by itself whenever you plug in or remove a connection.")
        v.addWidget(self.done_text)
        self.test_after = QRadioButton("Test my speed now")
        self.test_after.setChecked(True)
        self.skip_test = QRadioButton("Skip for now")
        g = QButtonGroup(self)
        g.addButton(self.test_after)
        g.addButton(self.skip_test)
        v.addWidget(self.test_after)
        v.addWidget(self.skip_test)
        v.addWidget(_text("Everything can be changed later from Home or Advanced settings.", grey=True))
        v.addStretch(1)

    # ---------------------------------------------------------- navigation
    def go(self, i: int):
        i = max(0, min(i, self.stack.count() - 1))
        if i == 1:
            self._fill_system()
        if i == 2:
            self._phone_changed()
        self.stack.setCurrentIndex(i)
        names = ["Welcome", "Your system", "Proxy", "Install", "Done"]
        self.steps.setText("   ›   ".join(f"<b>{n}</b>" if k == i else n for k, n in enumerate(names)))
        self.steps.setTextFormat(Qt.TextFormat.RichText)
        self.back_btn.setVisible(0 < i < 4)
        self.cancel_btn.setVisible(i < 4)
        self.next_btn.setText("Finish" if i == 4 else "Next")
        self.next_btn.setEnabled(i != 3 or self.setup_ok)

    def _next(self):
        i = self.stack.currentIndex()
        if i == 4:
            self.finished_setup.emit(self.test_after.isChecked())
            self.accept()
        else:
            self.go(i + 1)
