#!/usr/bin/env python3
"""Smart Routing window.

Pages: Home, Details, Settings, Check and repair, Activity.
Everything a person sees is plain English. Anything that changes the system
goes through the `smart-routing` command with pkexec (one password prompt).
"""
from __future__ import annotations

import json
import shutil
import subprocess
import sys
import time
from pathlib import Path

from PyQt6.QtCore import QThread, QTimer, Qt, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QIcon
from PyQt6.QtWidgets import (
    QAbstractItemView,
    QApplication,
    QCheckBox,
    QComboBox,
    QFileDialog,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QHeaderView,
    QListWidget,
    QListWidgetItem,
    QMenu,
    QStackedWidget,
    QToolButton,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMessageBox,
    QScrollArea,
    QPlainTextEdit,
    QPushButton,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
    QWidget,
)

from smart_routing import health as health_mod
from smart_routing import networks as networks_mod
from smart_routing import notify as notify_mod
from smart_routing import speedtest as speed_mod
from smart_routing import traffic
from smart_routing.config import (
    DEFAULT_CONFIG_FILE,
    DEFAULT_WEIGHTS_FILE,
    DEFAULT_WHITELIST_FILE,
    load_whitelist,
    save_whitelist,
    Tun2SocksConfig,
    detect_proxy,
    load_weights,
)
from smart_routing.diagnostics import check_dependencies, check_files, verify_system
from smart_routing.names import display_names, friendly_name
from smart_routing.plain import _verify_name, describe_alert_result, describe_check, describe_event, paused_sentence, describe_log_line, describe_setup, describe_verify, group_log_entries
from smart_routing.privileges import SetupNeeded, with_package_path
from smart_routing.routing import apply_current
from smart_routing.shares import MAX_SHARE, from_speeds
from smart_routing.status import get_status_data
from smart_routing_gui.wizard import SetupWizard

CONFIG_FILE = DEFAULT_CONFIG_FILE
WEIGHTS_FILE = DEFAULT_WEIGHTS_FILE
WHITELIST_FILE = DEFAULT_WHITELIST_FILE
SETUP_MARKER = "/usr/local/bin/smart-multipath.sh"

GREEN = "#2e9e5b"
AMBER = "#c77f00"
RED = "#c0392b"
GREY = "#5b6470"

STYLE = """
QTabBar::tab { padding: 8px 18px; }
QGroupBox {
    border: 1px solid palette(mid); border-radius: 8px;
    margin-top: 16px; padding: 12px 10px 10px 10px; font-weight: 600;
}
QGroupBox::title { subcontrol-origin: margin; subcontrol-position: top left; left: 12px; padding: 0 4px; }
QGroupBox QLabel, QGroupBox QTableWidget, QGroupBox QLineEdit, QGroupBox QComboBox,
QGroupBox QPushButton, QGroupBox QPlainTextEdit, QGroupBox QCheckBox { font-weight: normal; }
QHeaderView::section { padding: 6px 8px; font-weight: 600; }
QTableWidget { border: none; gridline-color: transparent; }
QPushButton { padding: 6px 14px; }
QCheckBox#power { font-weight: 600; spacing: 10px; }
QCheckBox#power::indicator { width: 40px; height: 22px; border-radius: 11px; background: #8a8f98; }
QCheckBox#power::indicator:checked { background: #2e9e5b; }
QListWidget#nav { border: none; font-size: 14px; }
QListWidget#nav::item { padding: 10px 12px; border-radius: 6px; }
QListWidget#nav::item:selected { background: palette(highlight); color: palette(highlighted-text); }
"""


# ---------------------------------------------------------------- helpers

def run_cmd(cmd: list[str], timeout: int = 30) -> tuple[int, str, str]:
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
        return p.returncode, p.stdout, p.stderr
    except Exception as e:
        return 1, "", str(e)


def ip_json(*args: str):
    rc, out, _ = run_cmd(["ip", "-j", *args], timeout=10)
    try:
        return json.loads(out) if rc == 0 and out.strip() else []
    except Exception:
        return []


def pkexec(args: list[str], timeout: int = 120) -> tuple[int, str, str]:
    try:
        cmd = ["pkexec"] + with_package_path(args)
    except SetupNeeded as e:
        return 1, "", str(e)
    return run_cmd(cmd, timeout=timeout)


def cli_args(*args: str) -> list[str]:
    return [sys.executable, "-m", "smart_routing.cli", *args]


# The smallest the window can be made. Pages scroll when it is smaller than they need.
MIN_WINDOW = (720, 480)

# Proxy events that mean something needs the person. Others show in the table.
PROBLEM_EVENTS = ("proxy-not-found", "proxy-no-gateway")


def state_color(headline: str) -> str:
    """Green when working, amber when it needs you, grey otherwise."""
    if headline.startswith("Working"):
        return GREEN
    if headline in ("Needs attention", "No connection found", "Not sharing"):
        return AMBER
    return GREY


def summarize_health(data: dict, is_set_up: bool) -> tuple[str, str, str, str]:
    """Return (headline, detail, button label, button action). Action: setup, fix or none."""
    if not is_set_up:
        return ("Not set up yet",
                "Smart Routing needs a one-time setup before it can combine your connections.",
                "Set up Smart Routing", "setup")
    if data.get("enabled") is False:
        return ("Turned off",
                "Smart Routing is off. Your computer is using normal internet, one connection at a time.",
                "Turn on", "enable")
    plan = data.get("plan", {})
    uplinks = plan.get("uplinks", [])
    # A paused connection is not a fault to fix. It comes back by itself.
    paused = plan.get("unhealthy", [])
    labels = display_names(paused)
    pause_notes = [paused_sentence(labels.get(n, n)) for n in paused]
    warnings = [w for w in plan.get("warnings", []) if w not in pause_notes]
    pause_detail = " ".join(pause_notes + ["It comes back by itself when it works again."]) if pause_notes else ""
    n = len(uplinks)
    managed = [r for r in data.get("default_routes", []) if r.get("metric") == 10]
    if n >= 1 and not managed and "default_routes" in data:
        return ("Not sharing",
                f"You have {n} connection{'s' if n != 1 else ''}, but Smart Routing is not sharing them right now.",
                "Fix it", "fix")
    if n == 0:
        return ("No connection found",
                "Plug in a cable, join Wi-Fi or connect your phone or proxy. Smart Routing will pick it up.",
                "Check again", "fix")
    if warnings:
        return ("Needs attention", warnings[0], "Fix it", "fix")
    if n == 1:
        return ("Working, with one connection",
                pause_detail or "Add a second connection and Smart Routing will share traffic between them.", "", "none")
    return (f"Working, sharing {n} connections",
            pause_detail or "New downloads and web pages are spread across your connections.", "", "none")


def speed_cell(r: dict) -> str:
    if r.get("ok"):
        return f"{r['mbps']} Mbps, {r['latency_ms']} ms ({r.get('verdict', 'Working')})"
    return r.get("verdict", "No internet")


def is_connection(name: str, tun_if: str) -> bool:
    from smart_routing.discovery import is_candidate_iface
    return name == tun_if or is_candidate_iface(name)


def app_icon() -> QIcon:
    """The app icon: the installed theme icon if there is one, else the copy bundled with the program."""
    bundled = Path(__file__).resolve().parent.parent / "smart_routing" / "resources" / "smart-routing.svg"
    return QIcon.fromTheme("smart-routing", QIcon(str(bundled)))


def scrolling(page: QWidget) -> QScrollArea:
    """Let a page scroll instead of forcing the whole window to be as tall as the page.

    Without this, the tallest page (Settings) set a minimum window height of about 1000 px,
    so the window could not be made shorter, and did not fit a small laptop screen.
    """
    area = QScrollArea()
    area.setWidgetResizable(True)
    area.setFrameShape(QFrame.Shape.NoFrame)
    area.setWidget(page)
    return area


def card(title: str) -> tuple[QGroupBox, QVBoxLayout]:
    box = QGroupBox(title)
    lay = QVBoxLayout(box)
    lay.setSpacing(8)
    return box, lay


def make_table(headers: list[str], stretch_col: int = 0) -> QTableWidget:
    t = QTableWidget(0, len(headers))
    t.setHorizontalHeaderLabels(headers)
    t.verticalHeader().setVisible(False)
    t.verticalHeader().setDefaultSectionSize(34)
    t.setAlternatingRowColors(True)
    t.setEditTriggers(QAbstractItemView.EditTrigger.NoEditTriggers)
    t.setSelectionMode(QAbstractItemView.SelectionMode.NoSelection)
    t.setFocusPolicy(Qt.FocusPolicy.NoFocus)
    h = t.horizontalHeader()
    for c in range(len(headers)):
        h.setSectionResizeMode(c, QHeaderView.ResizeMode.Stretch if c == stretch_col else QHeaderView.ResizeMode.ResizeToContents)
    return t


def mark_item(ok: bool | None, text: str) -> QTableWidgetItem:
    """A check mark cell: True = green tick, False = red cross, None = grey dash."""
    sym, color = {True: ("✓", GREEN), False: ("✕", RED), None: ("–", GREY)}[ok]
    it = QTableWidgetItem(f"{sym}  {text}")
    it.setForeground(QColor(color))
    return it


# ---------------------------------------------------------------- proxy scan thread

class ProxyScanWorker(QThread):
    """Looks for a proxy on the networks you are connected to, without freezing the window."""

    done = pyqtSignal(list)

    def __init__(self, ports: list[int], parent=None):
        super().__init__(parent)
        self.ports = ports

    def run(self):
        try:
            self.done.emit(networks_mod.find_proxies(self.ports))
        except Exception:
            self.done.emit([])


# ---------------------------------------------------------------- speed test thread

class SpeedWorker(QThread):
    """Runs the speed test in the background so the window never freezes."""

    progress = pyqtSignal(str, dict)   # connection name, result
    finished_all = pyqtSignal(dict)    # combined result, or {}

    def __init__(self, names: list[str], url: str, parent=None):
        super().__init__(parent)
        self.names = names
        self.url = url

    def run(self):
        for n in self.names:
            r = speed_mod.probe(n, self.url, speed_mod.FULL_SECONDS)
            r["verdict"] = speed_mod.verdict(r)
            self.progress.emit(n, r)
        combined = {}
        if len(self.names) > 1:
            combined = speed_mod.test_combined(self.url, speed_mod.FULL_SECONDS)
        self.finished_all.emit(combined)


# ---------------------------------------------------------------- window

HOME_COLS = ["Connection", "Status", "Sharing", "Speed test", "Share", "Right now"]
C_NAME, C_STATUS, C_SHARING, C_SPEED, C_SHARE, C_NOW = range(6)


class Main(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("Smart Routing")
        self.setWindowIcon(app_icon())
        self.resize(1120, 760)
        self.setMinimumSize(*MIN_WINDOW)  # small enough for a laptop screen; pages scroll
        self.setStyleSheet(STYLE)

        root = QWidget()
        self.setCentralWidget(root)
        layout = QVBoxLayout(root)
        layout.setContentsMargins(10, 10, 10, 6)
        # Home is the main screen. Advanced pages open from Home and have a way back.
        self.stack = QStackedWidget()
        layout.addWidget(self.stack)
        self.home, self.dashboard, self.config_tab, self.setup_tab, self.logs_tab = (QWidget() for _ in range(5))
        self.stack.addWidget(self.home)
        self.advanced = QWidget()
        self.stack.addWidget(self.advanced)
        self.ADV_PAGES = [
            (self.dashboard, "Connection details"),
            (self.config_tab, "Settings"),
            (self.setup_tab, "Check and repair"),
            (self.logs_tab, "Activity"),
        ]
        self._build_advanced_shell()

        # state
        self._home_action = "none"
        self._speed: dict[str, dict] = {}
        self._speed_combined: dict = {}
        self._speed_worker = None
        self._pool: list[str] = []
        self._building = False
        self._home_sig = None
        self._data: dict = {}
        self._rows: list[list[str]] = []
        self._weights: dict[str, int] = {}
        self._counters: dict[str, tuple[int, int]] = {}
        self._counters_at = time.monotonic()
        self._first_counters: dict[str, tuple[int, int]] = {}
        self._rates: dict[str, tuple[float, float]] = {}

        self._build_home()
        self._build_dashboard()
        self._build_config()
        self._build_setup()
        self._build_logs()

        self.status = QLabel("Ready")
        self.status.setStyleSheet(f"color: {GREY};")
        layout.addWidget(self.status)


        self.timer = QTimer(self)
        self.timer.timeout.connect(self.refresh_dashboard)
        self.timer.start(5000)
        self.traffic_timer = QTimer(self)
        self.traffic_timer.timeout.connect(self._tick_traffic)
        self.traffic_timer.start(1000)

        self._wizard = None
        self.refresh_dashboard()
        self.load_config_editor()
        if not Path(SETUP_MARKER).exists():
            QTimer.singleShot(400, self.open_wizard)  # first launch: guide the user

    # ============================================================ navigation
    def _build_advanced_shell(self):
        outer = QVBoxLayout(self.advanced)
        outer.setContentsMargins(8, 8, 8, 0)
        top = QHBoxLayout()
        back = QPushButton("←  Home")
        back.clicked.connect(self.show_home)
        top.addWidget(back)
        self.adv_title = QLabel("")
        tf = QFont(); tf.setPointSize(15); tf.setBold(True)
        self.adv_title.setFont(tf)
        top.addSpacing(12)
        top.addWidget(self.adv_title)
        top.addStretch(1)
        outer.addLayout(top)

        body = QHBoxLayout()
        self.nav = QListWidget()
        self.nav.setObjectName("nav")
        self.nav.setFixedWidth(200)
        for _w, title in self.ADV_PAGES:
            self.nav.addItem(title)
        body.addWidget(self.nav)
        self.adv_stack = QStackedWidget()
        self._page_frames: dict[QWidget, QScrollArea] = {}
        for w, _t in self.ADV_PAGES:
            self._page_frames[w] = scrolling(w)
            self.adv_stack.addWidget(self._page_frames[w])
        body.addWidget(self.adv_stack, 1)
        outer.addLayout(body, 1)
        self.nav.currentRowChanged.connect(self._nav_changed)

    def _nav_changed(self, row: int):
        if row < 0:
            return
        w, title = self.ADV_PAGES[row]
        self.adv_stack.setCurrentWidget(self._page_frames[w])
        self.adv_title.setText(title)
        self._on_page_shown(w)

    def open_advanced(self, page: QWidget | None = None):
        page = page or self.dashboard
        row = [w for w, _ in self.ADV_PAGES].index(page)
        self.stack.setCurrentWidget(self.advanced)
        if self.nav.currentRow() == row:
            self._nav_changed(row)
        else:
            self.nav.setCurrentRow(row)

    def show_home(self):
        self.stack.setCurrentWidget(self.home)
        self.refresh_dashboard()

    def current_page(self) -> QWidget:
        if self.stack.currentWidget() is self.home:
            return self.home
        shown = self.adv_stack.currentWidget()
        return next(page for page, frame in self._page_frames.items() if frame is shown)

    def open_wizard(self):
        if self._wizard is not None:
            self._wizard.raise_()
            return
        self._wizard = SetupWizard(self)
        self._wizard.finished_setup.connect(self._wizard_finished)
        self._wizard.finished.connect(self._wizard_closed)
        self._wizard.open()

    def _wizard_finished(self, test_speed: bool):
        self.load_config_editor()
        self.show_home()
        if test_speed:
            QTimer.singleShot(500, self.run_speed_test)

    def _wizard_closed(self, *_):
        self._wizard = None
        self.refresh_dashboard()

    # ---- main switch
    def set_power(self, on: bool):
        if not on:
            ask = QMessageBox.question(
                self, "Turn off Smart Routing?",
                "Your computer will go back to normal internet, using one connection at a time. "
                "You can turn Smart Routing on again at any time.")
            if ask != QMessageBox.StandardButton.Yes:
                self._sync_power()
                return
        rc, out, err = pkexec(cli_args("on" if on else "off"))
        if rc != 0:
            self.err(f"Could not turn Smart Routing {'on' if on else 'off'}.\n\n{(err or out).strip()[:600] or 'The password prompt was closed.'}")
        self.status.setText(("Smart Routing is on" if on else "Smart Routing is off") if rc == 0 else "Nothing changed")
        self._home_sig = None
        QTimer.singleShot(0, self.refresh_dashboard)

    def _sync_power(self):
        enabled = self._data.get("enabled", True) is not False
        self.power.blockSignals(True)
        self.power.setChecked(enabled)
        self.power.setText("Smart Routing is on" if enabled else "Smart Routing is off")
        self.power.blockSignals(False)
        self.power.setVisible(Path(SETUP_MARKER).exists())

    # ============================================================ Home
    def _build_home(self):
        layout = QVBoxLayout(self.home)
        layout.setContentsMargins(16, 10, 16, 12)
        layout.setSpacing(12)

        bar = QHBoxLayout()
        self.power = QCheckBox("Smart Routing is on")
        self.power.setObjectName("power")
        self.power.setChecked(True)
        self.power.setToolTip("Main switch. Off puts your computer back on normal internet. Asks for your password.")
        self.power.toggled.connect(self.set_power)
        bar.addWidget(self.power)
        bar.addStretch(1)
        self.adv_btn = QToolButton()
        self.adv_btn.setText("Advanced settings  ▾")
        self.adv_btn.setPopupMode(QToolButton.ToolButtonPopupMode.InstantPopup)
        self.adv_btn.setStyleSheet("QToolButton { padding: 6px 12px; } QToolButton::menu-indicator { image: none; }")
        menu = QMenu(self.adv_btn)
        for w, title in [(self.dashboard, "Connection details"), (self.config_tab, "Settings: proxy and speed test"),
                         (self.setup_tab, "Check and repair"), (self.logs_tab, "Activity")]:
            menu.addAction(title, lambda p=w: self.open_advanced(p))
        menu.addSeparator()
        menu.addAction("Run setup again", self.open_wizard)
        self.adv_btn.setMenu(menu)
        bar.addWidget(self.adv_btn)
        layout.addLayout(bar)

        self.home_headline = QLabel("Checking...")
        f = QFont(); f.setPointSize(26); f.setBold(True)
        self.home_headline.setFont(f)
        layout.addWidget(self.home_headline)

        self.home_detail = QLabel("")
        self.home_detail.setWordWrap(True)
        d = QFont(); d.setPointSize(13)
        self.home_detail.setFont(d)
        layout.addWidget(self.home_detail)

        # What the proxy hook last saw. Always shown here, so a missed desktop banner hides nothing.
        self.home_event = QLabel("")
        self.home_event.setWordWrap(True)
        self.home_event.setStyleSheet(f"color: {AMBER};")
        self.home_event.hide()
        layout.addWidget(self.home_event)

        self.home_button = QPushButton("")
        self.home_button.setMinimumHeight(48)
        self.home_button.clicked.connect(self._on_home_button)
        self.home_button.hide()
        layout.addWidget(self.home_button)

        self.home_ipv6 = QFrame()
        self.home_ipv6.setStyleSheet(f"QFrame {{ border: 1px solid {AMBER}; border-radius: 8px; }} QLabel {{ border: none; }}")
        iv = QHBoxLayout(self.home_ipv6)
        iv.setContentsMargins(12, 8, 8, 8)
        self.home_ipv6_text = QLabel("")
        self.home_ipv6_text.setWordWrap(True)
        iv.addWidget(self.home_ipv6_text, 1)
        self.home_ipv6_btn = QPushButton("Fix this")
        self.home_ipv6_btn.clicked.connect(self.fix_ipv6)
        iv.addWidget(self.home_ipv6_btn)
        self.home_ipv6.hide()
        layout.addWidget(self.home_ipv6)

        self.home_conn_label = QLabel("Your connections")
        cf = QFont(); cf.setPointSize(12); cf.setBold(True)
        self.home_conn_label.setFont(cf)
        layout.addWidget(self.home_conn_label)

        self.home_table = make_table(HOME_COLS, stretch_col=C_SPEED)
        self.home_table.itemChanged.connect(self._on_sharing_toggled)
        self.home_table.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAsNeeded)
        layout.addWidget(self.home_table)

        self.home_speed_row = QWidget()
        sr = QHBoxLayout(self.home_speed_row)
        sr.setContentsMargins(0, 0, 0, 0)
        self.home_speed_btn = QPushButton("Test speed")
        self.home_speed_btn.setMinimumHeight(36)
        self.home_speed_btn.clicked.connect(self.run_speed_test)
        sr.addWidget(self.home_speed_btn)
        self.home_balance_btn = QPushButton("Use these speeds as shares")
        self.home_balance_btn.setMinimumHeight(36)
        self.home_balance_btn.setToolTip("Faster connections get a bigger share of new downloads. Asks for your password once.")
        self.home_balance_btn.clicked.connect(self.balance_by_speed)
        self.home_balance_btn.hide()
        sr.addWidget(self.home_balance_btn)
        self.home_speed_line = QLabel("")
        self.home_speed_line.setWordWrap(True)
        sr.addWidget(self.home_speed_line, 1)
        layout.addWidget(self.home_speed_row)

        self.home_hint = QLabel(
            "Share decides how many new downloads each connection gets: 2× gets about twice as many as 1×. "
            "One big download uses one connection; many downloads at once use all of them. "
            "The speed test uses a little data on each connection."
        )
        self.home_hint.setWordWrap(True)
        self.home_hint.setStyleSheet(f"color: {GREY};")
        layout.addWidget(self.home_hint)
        # Keeps everything at the top when the list is hidden (first run).
        layout.addStretch(0)

    def _on_home_button(self):
        if self._home_action == "setup":
            self.open_wizard()
        elif self._home_action == "enable":
            self.set_power(True)
        elif self._home_action == "fix":
            self.apply_multipath()

    def _update_home(self, data: dict, rows: list[list[str]]):
        self._data = data or self._data
        self._sync_power()
        is_set_up = Path(SETUP_MARKER).exists()
        headline, detail, button, action = summarize_health(data, is_set_up)
        color = state_color(headline)
        self.home_headline.setText(headline)
        self.home_headline.setStyleSheet(f"color: {color};")
        self.home_button.setStyleSheet(
            f"QPushButton {{ background-color: {color}; color: white; font-size: 16px;"
            " font-weight: bold; border: none; border-radius: 8px; padding: 10px; }"
        )
        self.home_detail.setText(detail)
        ev = data.get("last_event") or {}
        ev_text = describe_event(ev) if ev.get("name") in PROBLEM_EVENTS and is_set_up else ""
        self.home_event.setText(ev_text)
        self.home_event.setVisible(bool(ev_text))
        self._home_action = action
        self.home_button.setVisible(action != "none")
        self.home_button.setText(button)
        for w in (self.home_conn_label, self.home_table, self.home_hint, self.home_speed_row):
            w.setVisible(is_set_up)
        risk = data.get("ipv6_risk") if is_set_up else None
        self.home_ipv6.setVisible(bool(risk))
        if risk:
            self.home_ipv6_text.setText(
                "Some websites may skip your proxy. "
                f"IPv6 is on for {risk.get('connection', 'your proxy Wi-Fi')}."
            )

        plan = data.get("plan", {})
        pool = {u.get("name"): u.get("weight", 1) for u in plan.get("uplinks", [])}
        self._pool = sorted(pool)
        switched_off = set(plan.get("switched_off", []))
        proxy_under = plan.get("proxy_underlying")
        tun_if = data.get("config", {}).get("tun_interface", "tun0")
        tun_up = plan.get("tun_up")
        turned_off = data.get("enabled") is False
        if turned_off:
            pool = {}
            self._pool = []

        home_rows = []  # (ifname, status, sharing text, state, share)
        for ifn, state, _ip, gw, _role, _w in rows:
            if not gw and ifn != tun_if:
                continue
            if ifn == tun_if and not tun_up and ifn not in switched_off:
                continue
            status = "Connected" if state.upper() in ("UP", "UNKNOWN") else state.title()
            share = int(self._weights.get(ifn, pool.get(ifn, 1)) or 1)
            if turned_off:
                home_rows.append((ifn, status, "Paused", "fixed", 0))
            elif ifn in switched_off:
                home_rows.append((ifn, status, "Off", "off", share))
            elif ifn in pool:
                home_rows.append((ifn, status, "On", "on", int(pool[ifn])))
            elif tun_up and ifn == proxy_under:
                home_rows.append((ifn, status, "Kept for proxy", "fixed", 0))
            else:
                home_rows.append((ifn, status, "Not used", "fixed", 0))

        sig = (tuple(home_rows), tuple(sorted((k, v.get("verdict"), v.get("mbps")) for k, v in self._speed.items())))
        if sig != self._home_sig:
            self._home_sig = sig
            self._fill_home_table(home_rows, tun_if)
        self._paint_rates()
        has_two = sum(1 for r in self._speed.values() if r.get("ok")) >= 2
        self.home_balance_btn.setVisible(has_two and self._speed_worker is None)
        self.home_speed_btn.setEnabled(self._speed_worker is None and bool(self._pool))

    def _fill_home_table(self, home_rows, tun_if):
        self._building = True
        try:
            t = self.home_table
            t.setRowCount(len(home_rows))
            for r, (ifn, status, sharing, st, share) in enumerate(home_rows):
                name = QTableWidgetItem(friendly_name(ifn, tun_if))
                name.setData(Qt.ItemDataRole.UserRole, ifn)
                name.setToolTip(f"Adapter: {ifn}")
                f = name.font(); f.setBold(True); name.setFont(f)
                t.setItem(r, C_NAME, name)

                stat = QTableWidgetItem(status)
                stat.setForeground(QColor(GREEN if status == "Connected" else GREY))
                t.setItem(r, C_STATUS, stat)

                shr = QTableWidgetItem(sharing)
                if st in ("on", "off"):
                    shr.setFlags(Qt.ItemFlag.ItemIsEnabled | Qt.ItemFlag.ItemIsUserCheckable)
                    shr.setCheckState(Qt.CheckState.Checked if st == "on" else Qt.CheckState.Unchecked)
                    shr.setToolTip("Untick to stop using this connection. Asks for your password.")
                else:
                    shr.setFlags(Qt.ItemFlag.ItemIsEnabled)
                    shr.setForeground(QColor(GREY))
                t.setItem(r, C_SHARING, shr)

                res = self._speed.get(ifn)
                sp = QTableWidgetItem(speed_cell(res) if res else "")
                if res:
                    v = res.get("verdict")
                    sp.setForeground(QColor(GREEN if v == "Working" else AMBER if v == "Slow" else RED))
                    if res.get("error"):
                        sp.setToolTip(res["error"])
                t.setItem(r, C_SPEED, sp)

                t.setItem(r, C_SHARE, QTableWidgetItem(""))
                if st == "on":
                    t.setCellWidget(r, C_SHARE, self._share_box(ifn, share))
                else:
                    t.removeCellWidget(r, C_SHARE)

                now = QTableWidgetItem("")
                now.setData(Qt.ItemDataRole.UserRole, ifn)
                t.setItem(r, C_NOW, now)
        finally:
            self._building = False
        self._fit_home_table()

    def _fit_home_table(self):
        """Make the list exactly as tall as its rows (up to 8), so there is no empty block."""
        t = self.home_table
        rows = min(max(t.rowCount(), 1), 8)
        h = t.horizontalHeader().height() + rows * t.verticalHeader().defaultSectionSize() + 2 * t.frameWidth() + 2
        t.setFixedHeight(h)

    def _share_box(self, ifn: str, share: int) -> QComboBox:
        box = QComboBox()
        for n in range(1, MAX_SHARE + 1):
            box.addItem(f"{n}×" + ("  (normal)" if n == 1 else ""), n)
        if share > MAX_SHARE:
            box.addItem(f"{share}×", share)
        box.setCurrentIndex(max(box.findData(share), 0))
        box.setToolTip("How many new downloads this connection gets. Asks for your password.")
        box.currentIndexChanged.connect(lambda _i, b=box, n=ifn: self._on_share_changed(n, b.currentData()))
        return box

    def _on_share_changed(self, ifn: str, value: int):
        if self._building:
            return
        rc, out, err = pkexec(cli_args("shares", f"{ifn}={value}"))
        if rc != 0:
            self.err(f"Could not change the share for {friendly_name(ifn)}.\n\n{(err or out).strip()[:600]}")
        self.status.setText(f"{friendly_name(ifn)} share is now {value}×" if rc == 0 else "Share not changed")
        self._home_sig = None
        QTimer.singleShot(0, self.refresh_dashboard)

    def _on_sharing_toggled(self, item):
        """The Sharing tick box: switch a connection on or off."""
        if self._building or item.column() != C_SHARING:
            return
        ifn = self.home_table.item(item.row(), C_NAME).data(Qt.ItemDataRole.UserRole)
        state = "on" if item.checkState() == Qt.CheckState.Checked else "off"
        rc, out, err = pkexec(cli_args("switch", ifn, state))
        if rc != 0:
            self.err(f"Could not switch {friendly_name(ifn)} {state}.\n\n{(err or out).strip()[:600]}")
        self.status.setText(f"{friendly_name(ifn)} is now {state}" if rc == 0 else "Switch failed")
        self._home_sig = None
        # Redraw after this signal returns, not inside it.
        QTimer.singleShot(0, self.refresh_dashboard)

    # ---- live traffic
    def _tick_traffic(self):
        names = [r[0] for r in self._rows]
        cur = traffic.read_counters(names)
        now = time.monotonic()
        self._rates = traffic.rates(self._counters, cur, now - self._counters_at)
        for n, v in cur.items():
            self._first_counters.setdefault(n, v)
        self._counters, self._counters_at = cur, now
        self._paint_rates()

    def _paint_rates(self):
        self._building = True
        try:
            t = self.home_table
            for r in range(t.rowCount()):
                it = t.item(r, C_NOW)
                if it is None:
                    continue
                ifn = it.data(Qt.ItemDataRole.UserRole)
                down, up = self._rates.get(ifn, (0.0, 0.0))
                it.setText(f"↓ {traffic.human_rate(down)}   ↑ {traffic.human_rate(up)}" if ifn in self._rates else "")
            d = self.details_table
            for r in range(d.rowCount()):
                it = d.item(r, 0)
                if it is None:
                    continue
                ifn = it.data(Qt.ItemDataRole.UserRole)
                if ifn in self._counters and ifn in self._first_counters:
                    rx = self._counters[ifn][0] - self._first_counters[ifn][0]
                    tx = self._counters[ifn][1] - self._first_counters[ifn][1]
                    d.item(r, 7).setText(f"↓ {traffic.human_bytes(max(rx, 0))}  ↑ {traffic.human_bytes(max(tx, 0))}")
        finally:
            self._building = False

    # ---- speed test
    def _speed_url(self) -> str:
        try:
            return Tun2SocksConfig.load(CONFIG_FILE).speedtest_url
        except Exception:
            return speed_mod.DEFAULT_URL

    def run_speed_test(self):
        if self._speed_worker is not None or not self._pool:
            return
        self._speed.clear()
        self._speed_combined = {}
        self._home_sig = None
        self.home_speed_btn.setEnabled(False)
        self.home_balance_btn.hide()
        self.home_speed_btn.setText("Testing...")
        self.home_speed_line.setText("Testing each connection for a few seconds...")
        self._speed_worker = SpeedWorker(list(self._pool), self._speed_url(), self)
        self._speed_worker.progress.connect(self._on_speed_progress)
        self._speed_worker.finished_all.connect(self._on_speed_done)
        self._speed_worker.finished.connect(self._speed_worker.deleteLater)
        self._speed_worker.start()

    def _on_speed_progress(self, ifn: str, result: dict):
        self._speed[ifn] = result
        self.home_speed_line.setText(f"Tested {friendly_name(ifn)}. Next...")
        self._redraw_home()

    def _on_speed_done(self, combined: dict):
        self._speed_combined = combined
        good = [r["mbps"] for r in self._speed.values() if r.get("ok")]
        if combined.get("ok"):
            tail = f" (alone they add up to {round(sum(good), 1)} Mbps)" if len(good) > 1 else ""
            self.home_speed_line.setText(f"All together: {combined['mbps']} Mbps{tail}")
        elif combined:
            self.home_speed_line.setText(f"All together: could not test. {combined.get('error', '')}")
        else:
            self.home_speed_line.setText("Done.")
        weak = [friendly_name(n) for n, r in self._speed.items() if r.get("verdict") in ("Slow", "No internet")]
        if weak:
            self.home_speed_line.setText(
                self.home_speed_line.text()
                + f"\n{' and '.join(weak)} {'is' if len(weak) == 1 else 'are'} slow or not answering. "
                "You can untick it to stop using it."
            )
        self._speed_worker = None
        self.home_speed_btn.setText("Test again")
        self._redraw_home()

    def _redraw_home(self):
        self._home_sig = None
        if self._data:
            self._update_home(self._data, self._rows)

    def balance_by_speed(self):
        wanted = from_speeds({n: r for n, r in self._speed.items() if n in self._pool})
        if not wanted:
            self.info("Run the speed test first.")
            return
        listing = "\n".join(f"  {friendly_name(n)}: {v}×" for n, v in sorted(wanted.items(), key=lambda x: -x[1]))
        if QMessageBox.question(self, "Smart Routing", f"Set these shares?\n\n{listing}") != QMessageBox.StandardButton.Yes:
            return
        rc, out, err = pkexec(cli_args("shares", *[f"{n}={v}" for n, v in sorted(wanted.items())]))
        if rc != 0:
            self.err(f"Shares were not changed.\n\n{(err or out).strip()[:600]}")
        else:
            self.status.setText("Shares set from the speed test")
        self._home_sig = None
        QTimer.singleShot(0, self.refresh_dashboard)

    # ============================================================ Details
    def _build_dashboard(self):
        layout = QVBoxLayout(self.dashboard)
        layout.setContentsMargins(14, 8, 14, 10)

        box, lay = card("How your internet is set up")
        self.details_summary = QLabel("")
        self.details_summary.setWordWrap(True)
        self.details_summary.setTextFormat(Qt.TextFormat.RichText)
        lay.addWidget(self.details_summary)
        layout.addWidget(box)

        box, lay = card("Connections")
        self.details_table = make_table(
            ["Connection", "Adapter", "Status", "Address", "Gateway", "Used for", "Share", "Since you opened the app"],
            stretch_col=5)
        lay.addWidget(self.details_table)
        layout.addWidget(box, 1)

        row = QHBoxLayout()
        box, lay = card("System checks")
        self.checks_table = make_table(["Check"], stretch_col=0)
        self.checks_table.horizontalHeader().setVisible(False)
        lay.addWidget(self.checks_table)
        b = QPushButton("Check again")
        b.clicked.connect(self.refresh_checks)
        lay.addWidget(b, 0, Qt.AlignmentFlag.AlignLeft)
        row.addWidget(box, 3)

        self.phone_box, lay = card("Proxy tunnel")
        self.phone_state = QLabel("")
        lay.addWidget(self.phone_state)
        pr = QHBoxLayout()
        for text, act in [("Start", "start"), ("Stop", "stop"), ("Restart", "restart")]:
            b = QPushButton(text)
            b.clicked.connect(lambda _c=False, a=act: self.service_action(a))
            pr.addWidget(b)
        lay.addLayout(pr)
        lay.addStretch(1)
        row.addWidget(self.phone_box, 2)
        layout.addLayout(row)

        actions = QHBoxLayout()
        for text, fn in [("Preview changes", self.preview_apply), ("Apply now (asks for password)", self.apply_multipath)]:
            b = QPushButton(text)
            b.clicked.connect(fn)
            actions.addWidget(b)
        actions.addStretch(1)
        self.tech_toggle = QCheckBox("Show technical details")
        self.tech_toggle.toggled.connect(lambda on: self.routes_text.setVisible(on))
        actions.addWidget(self.tech_toggle)
        layout.addLayout(actions)

        self.routes_text = QPlainTextEdit()
        self.routes_text.setReadOnly(True)
        self.routes_text.setFont(QFont("monospace"))
        self.routes_text.setMaximumHeight(170)
        self.routes_text.hide()
        layout.addWidget(self.routes_text)

    def _update_details(self, data: dict, rows: list[list[str]], addr_map: dict, routes_raw: str):
        cfg = data.get("config", {})
        plan = data.get("plan", {})
        tun_if = cfg.get("tun_interface", "tun0")
        pool = {u["name"]: u.get("weight", 1) for u in plan.get("uplinks", [])}
        off = set(plan.get("switched_off", []))
        under = plan.get("proxy_underlying")

        # plain summary
        lines = []
        if len(pool) >= 2:
            parts = ", ".join(f"<b>{friendly_name(n, tun_if)}</b> ({w}×)" for n, w in pool.items())
            lines.append(f"New downloads are shared across {len(pool)} connections: {parts}.")
        elif len(pool) == 1:
            n = next(iter(pool))
            lines.append(f"Only one connection is in use: <b>{friendly_name(n, tun_if)}</b>. Add another to start sharing.")
        else:
            lines.append("No connection is ready to share.")
        if plan.get("tun_up") and plan.get("proxy_ip"):
            via = f" over <b>{friendly_name(under)}</b>" if under else ""
            lines.append(f"Your proxy is at {plan['proxy_ip']}. Traffic to it always goes{via}, so it cannot loop.")
        elif data.get("proxy_mode") == "off":
            lines.append("The proxy is set to Off.")
        if off:
            lines.append("Switched off by you: " + ", ".join(f"<b>{friendly_name(n, tun_if)}</b>" for n in sorted(off)) + ".")
        for w in plan.get("warnings", []):
            lines.append(f"<span style='color:{AMBER}'>{w}</span>")
        self.details_summary.setText("<br>".join(lines))

        # connections table
        gw_map = {r[0]: r[3] for r in rows}
        state_map = {r[0]: r[1] for r in rows}
        names = [r[0] for r in rows if is_connection(r[0], tun_if) or r[3]]
        self._building = True
        try:
            t = self.details_table
            t.setRowCount(len(names))
            for i, n in enumerate(names):
                st = state_map.get(n, "").upper()
                if n in pool:
                    use = "Sharing"
                elif n in off:
                    use = "Switched off"
                elif n == under and plan.get("tun_up"):
                    use = "Proxy link"
                elif n == tun_if and not plan.get("tun_up"):
                    use = "Not used (no proxy found)"
                elif st not in ("UP", "UNKNOWN"):
                    use = "Unplugged"
                elif not gw_map.get(n) and n != tun_if:
                    use = "No internet route"
                else:
                    use = "Not used"
                status = "Connected" if st in ("UP", "UNKNOWN") else "Unplugged" if st == "DOWN" else st.title()
                share = pool.get(n, self._weights.get(n, 1))
                vals = [friendly_name(n, tun_if), n, status, addr_map.get(n, ""), gw_map.get(n, ""), use,
                        f"{share}×" if n in pool else "", ""]
                for c, v in enumerate(vals):
                    it = QTableWidgetItem(v)
                    if c == 0:
                        it.setData(Qt.ItemDataRole.UserRole, n)
                        f = it.font(); f.setBold(True); it.setFont(f)
                    if c == 2:
                        it.setForeground(QColor(GREEN if status == "Connected" else GREY))
                    if c == 5:
                        it.setForeground(QColor(GREEN if use == "Sharing" else GREY))
                        it.setToolTip({"Proxy link": "This connection carries the proxy, so it is kept out of sharing to avoid a loop.",
                                       "Switched off": "You switched this off on Home."}.get(use, use))
                    t.setItem(i, c, it)
        finally:
            self._building = False

        # proxy tunnel card
        has_t2s = shutil.which("tun2socks") is not None
        self.phone_box.setVisible(has_t2s and data.get("proxy_mode", "auto") != "off")
        svc = data.get("tun2socks", "")
        running = svc == "active"
        self.phone_state.setText(("Running" if running else "Stopped") + (f" ({plan.get('proxy_ip')})" if running and plan.get("proxy_ip") else ""))
        self.phone_state.setStyleSheet(f"color: {GREEN if running else GREY}; font-weight: 600;")

        # technical text
        tech = [routes_raw.strip(), "", "Plan:"] + [f"  {a}" for a in plan.get("actions", [])]
        if data.get("proxy_route"):
            tech += ["", f"Route to proxy: {data['proxy_route']}"]
        self.routes_text.setPlainText("\n".join(tech))

    def refresh_checks(self):
        try:
            cfg = Tun2SocksConfig.load(CONFIG_FILE)
            res = verify_system(cfg, WEIGHTS_FILE)
            checks = res.get("checks", [])
        except Exception:
            checks = []
        t = self.checks_table
        t.setRowCount(len(checks) or 1)
        if not checks:
            t.setItem(0, 0, mark_item(None, "Could not run the checks."))
            return
        for i, c in enumerate(checks):
            label = {
                "rp_filter.all==2": "Network setting for sharing (all)",
                "rp_filter.default==2": "Network setting for sharing (new adapters)",
                "fib_multipath_hash_policy==1": "Sharing works per connection",
                "config valid": "Proxy settings are valid",
                "metric10 multipath": "The shared route is in place",
                "metric10 single default": "The main route is in place",
                "metric10 absent when no uplinks": "No leftover routes",
                "proxy route avoids tun": "The proxy cannot loop",
                "proxy host route present": "The proxy is protected",
            }.get(c["name"], c["name"])
            it = mark_item(bool(c.get("ok")), label if c.get("ok") else _verify_name(c["name"]))
            if c.get("detail"):
                it.setToolTip(str(c["detail"]))
            t.setItem(i, 0, it)

    # ============================================================ Settings
    def _build_config(self):
        layout = QVBoxLayout(self.config_tab)
        layout.setContentsMargins(14, 8, 14, 10)

        box, lay = card("Proxy (optional)")
        intro = QLabel("Leave this on Automatic if you do not use a proxy. Smart Routing works without one.")
        intro.setWordWrap(True)
        lay.addWidget(intro)
        g = QGridLayout()
        self.cfg_mode = QComboBox()
        self.cfg_mode.addItem("Automatic: use a proxy if one is running", "auto")
        self.cfg_mode.addItem("Manual: use the values below", "manual")
        self.cfg_mode.addItem("Off: never use a proxy", "off")
        self.cfg_mode.currentIndexChanged.connect(self._mode_changed)
        self.cfg_proxy_ip = QLineEdit()
        self.cfg_proxy_port = QLineEdit()
        self.cfg_proxy_type = QLineEdit()
        self.cfg_tun = QLineEdit()
        g.addWidget(QLabel("Mode"), 0, 0)
        g.addWidget(self.cfg_mode, 0, 1)
        self.cfg_fields = [self.cfg_proxy_ip, self.cfg_proxy_port, self.cfg_proxy_type, self.cfg_tun]
        for i, (label, w) in enumerate([
            ("Proxy address", self.cfg_proxy_ip), ("Port", self.cfg_proxy_port),
            ("Type", self.cfg_proxy_type), ("Tunnel name", self.cfg_tun),
        ], start=1):
            g.addWidget(QLabel(label), i, 0)
            g.addWidget(w, i, 1)
        g.setColumnStretch(1, 1)
        lay.addLayout(g)
        self.cfg_note = QLabel("")
        self.cfg_note.setWordWrap(True)
        self.cfg_note.setStyleSheet(f"color: {GREY};")
        lay.addWidget(self.cfg_note)
        det = QPushButton("Detect now")
        det.clicked.connect(self.detect_proxy_now)
        lay.addWidget(det, 0, Qt.AlignmentFlag.AlignLeft)
        layout.addWidget(box)

        box, lay = card("Proxy networks (optional)")
        lab = QLabel("Tick the networks where your proxy is. When your computer joins one of them, "
                     "the proxy tunnel can start by itself. Only tick networks you trust.")
        lab.setWordWrap(True)
        lay.addWidget(lab)
        self.net_list = QListWidget()
        self.net_list.setMaximumHeight(150)
        lay.addWidget(self.net_list)
        net_row = QHBoxLayout()
        self.scan_btn = QPushButton("Find my proxy")
        self.scan_btn.setToolTip("Checks the networks you are connected to for a proxy. It ticks the ones that answer.")
        self.scan_btn.clicked.connect(self.scan_for_proxy)
        net_row.addWidget(self.scan_btn)
        refresh = QPushButton("Refresh list")
        refresh.clicked.connect(lambda: self._fill_networks(set(self._checked_networks())))
        net_row.addWidget(refresh)
        net_row.addStretch(1)
        lay.addLayout(net_row)
        other_row = QHBoxLayout()
        self.net_other = QLineEdit()
        self.net_other.setPlaceholderText("A network that is not in the list (optional)")
        other_row.addWidget(self.net_other, 1)
        add = QPushButton("Add")
        add.clicked.connect(self._add_other_network)
        other_row.addWidget(add)
        lay.addLayout(other_row)
        self.net_note = QLabel("")
        self.net_note.setWordWrap(True)
        self.net_note.setStyleSheet(f"color: {GREY};")
        lay.addWidget(self.net_note)
        layout.addWidget(box)

        box, lay = card("Speed test")
        lab = QLabel("The address the speed test downloads from.")
        lay.addWidget(lab)
        sb = QHBoxLayout()
        self.cfg_speed_url = QLineEdit()
        sb.addWidget(self.cfg_speed_url)
        reset = QPushButton("Reset")
        reset.clicked.connect(lambda: self.cfg_speed_url.setText(speed_mod.DEFAULT_URL))
        sb.addWidget(reset)
        lay.addLayout(sb)
        layout.addWidget(box)

        box, lay = card("Alerts and checks")
        self.cfg_alerts = QCheckBox("Show a desktop alert when my proxy connects or has a problem")
        lay.addWidget(self.cfg_alerts)
        alert_row = QHBoxLayout()
        test_btn = QPushButton("Send a test alert")
        test_btn.clicked.connect(self.send_test_alert)
        alert_row.addWidget(test_btn)
        alert_row.addStretch(1)
        lay.addLayout(alert_row)
        self.cfg_health = QCheckBox("Pause a connection that has no internet")
        lay.addWidget(self.cfg_health)
        health_note = QLabel("To tell, Smart Routing opens a connection to two public addresses "
                             f"({', '.join(h for h, _ in health_mod.parse_targets(health_mod.DEFAULT_TARGETS))}) "
                             "every 15 seconds, over each connection. It sends no data. "
                             "A paused connection comes back by itself.")
        health_note.setWordWrap(True)
        health_note.setStyleSheet(f"color: {GREY};")
        lay.addWidget(health_note)
        layout.addWidget(box)

        layout.addStretch(1)
        btns = QHBoxLayout()
        btns.addStretch(1)
        for text, fn in [("Undo changes", self.load_config_editor), ("Save", self.save_config_editor)]:
            b = QPushButton(text)
            b.setMinimumWidth(130)
            b.clicked.connect(fn)
            btns.addWidget(b)
        layout.addLayout(btns)

    def _mode(self) -> str:
        return self.cfg_mode.currentData() or "auto"

    def _mode_changed(self, *_):
        mode = self._mode()
        for w in self.cfg_fields:
            w.setEnabled(mode == "manual")
        self.cfg_note.setText({
            "auto": "Smart Routing finds the proxy by itself when one is running. Nothing to fill in.",
            "manual": "Smart Routing uses exactly these values.",
            "off": "The proxy is ignored. Your other connections are still shared.",
        }[mode])

    def load_config_editor(self):
        try:
            cfg = Tun2SocksConfig.load(CONFIG_FILE)
        except Exception:
            cfg = Tun2SocksConfig()
        idx = self.cfg_mode.findData(cfg.proxy_mode if cfg.proxy_mode in ("auto", "manual", "off") else "auto")
        self.cfg_mode.blockSignals(True)
        self.cfg_mode.setCurrentIndex(max(idx, 0))
        self.cfg_mode.blockSignals(False)
        self.cfg_proxy_ip.setText(cfg.proxy_ip)
        self.cfg_proxy_port.setText(cfg.proxy_port or "1080")
        self.cfg_proxy_type.setText(cfg.proxy_type or "socks5")
        self.cfg_tun.setText(cfg.tun_interface or "tun0")
        self.cfg_speed_url.setText(cfg.speedtest_url)
        self.cfg_alerts.setChecked(cfg.desktop_alerts != "off")
        self.cfg_health.setChecked(cfg.health_check != "off")
        self._mode_changed()
        try:
            ticked = set(load_whitelist(WHITELIST_FILE))
        except OSError:
            ticked = set()
        self._fill_networks(ticked)

    # ---- proxy networks: pick, do not type ----

    def _fill_networks(self, ticked: set[str]):
        """Show the networks saved on this computer, connected ones first, with `ticked` ones checked."""
        saved = networks_mod.saved_networks()
        known = {n["name"] for n in saved}
        self.net_list.clear()

        def add(name: str, text: str):
            item = QListWidgetItem(text)
            item.setData(Qt.ItemDataRole.UserRole, name)
            item.setFlags(item.flags() | Qt.ItemFlag.ItemIsUserCheckable)
            item.setCheckState(Qt.CheckState.Checked if name in ticked else Qt.CheckState.Unchecked)
            self.net_list.addItem(item)

        for n in saved:
            add(n["name"], f"{n['name']}   ({n['kind']}{', connected now' if n['active'] else ''})")
        # Names already on the list that this computer does not know are kept, not lost.
        for name in sorted(ticked - known, key=str.casefold):
            add(name, f"{name}   (not saved on this computer)")
        self.net_note.setText("" if saved else
                              "No saved networks were found. Is NetworkManager running? You can still add a name below.")

    def _checked_networks(self) -> list[str]:
        out = []
        for i in range(self.net_list.count()):
            item = self.net_list.item(i)
            if item.checkState() == Qt.CheckState.Checked:
                out.append(item.data(Qt.ItemDataRole.UserRole))
        return out

    def _tick_network(self, name: str):
        """Tick `name`, adding it to the list if it is not there."""
        for i in range(self.net_list.count()):
            item = self.net_list.item(i)
            if item.data(Qt.ItemDataRole.UserRole) == name:
                item.setCheckState(Qt.CheckState.Checked)
                return
        self._fill_networks(set(self._checked_networks()) | {name})

    def _add_other_network(self):
        name = self.net_other.text().strip()
        if not name:
            return
        self._tick_network(name)
        self.net_other.clear()

    def scan_for_proxy(self):
        """Look for a proxy on the networks you are connected to. Nothing is switched on."""
        try:
            port = int(self.cfg_proxy_port.text().strip() or 1080)
        except ValueError:
            port = 1080
        ports = [port] if port == 1080 else [port, 1080]
        self.scan_btn.setEnabled(False)
        self.net_note.setText("Looking for a proxy on your networks...")
        self._scan = ProxyScanWorker(ports, self)
        self._scan.done.connect(self._on_scan_done)
        self._scan.start()

    def _on_scan_done(self, found: list):
        self.scan_btn.setEnabled(True)
        if not found:
            self.net_note.setText("")
            self.info("No proxy answered on the networks you are connected to. "
                      "Check that the proxy is running, then try again.")
            return
        self._fill_networks(set(self._checked_networks()) | {f["name"] for f in found})
        lines = [f"{f['name']}: a proxy answered at {f['address']}, port {f['port']}." for f in found]
        self.net_note.setText("")
        self.info("\n".join(lines) + "\n\nIt is ticked. Press Save to keep it. "
                  "Only keep networks you trust: the tunnel sends all your traffic through the proxy.")

    def send_test_alert(self):
        """Runs as you, in your own session, so no password is needed."""
        try:
            res = notify_mod.send_test()
        except Exception as e:  # an alert problem must never crash the app
            self.err(f"The test alert could not be sent: {e}")
            return
        self.info(describe_alert_result(res))

    def detect_proxy_now(self):
        try:
            found = detect_proxy()
        except Exception:
            found = None
        if not found:
            self.info("No proxy is running right now. That is fine. Smart Routing works without one.")
            return
        # detect_proxy() returns a dict: ip, port, type, tun_interface.
        self.cfg_proxy_ip.setText(found["ip"])
        self.cfg_proxy_port.setText(found.get("port") or "1080")
        self.cfg_proxy_type.setText(found.get("type") or "socks5")
        self.cfg_tun.setText(found.get("tun_interface") or "tun0")
        self.info(f"Found a proxy at {found['ip']}:{found.get('port', '1080')}. "
                  "Press Save to keep these values, and choose Manual to use them as written.")

    def save_config_editor(self):
        # These files live in your own home folder, so no password is needed.
        try:
            cfg = Tun2SocksConfig.load(CONFIG_FILE)  # keeps any extra keys you added
        except Exception:
            cfg = Tun2SocksConfig()
        cfg.proxy_mode = self._mode()
        cfg.proxy_ip = self.cfg_proxy_ip.text().strip()
        cfg.proxy_port = self.cfg_proxy_port.text().strip() or "1080"
        cfg.proxy_type = self.cfg_proxy_type.text().strip() or "socks5"
        cfg.tun_interface = self.cfg_tun.text().strip() or "tun0"
        cfg.speedtest_url = self.cfg_speed_url.text().strip() or speed_mod.DEFAULT_URL
        cfg.desktop_alerts = "on" if self.cfg_alerts.isChecked() else "off"
        cfg.health_check = "on" if self.cfg_health.isChecked() else "off"
        problems = cfg.validate()
        if problems:
            self.err("Not saved. Please fix this:\n\n" + "\n".join(problems))
            return
        try:
            cfg.save(CONFIG_FILE)
            save_whitelist(self._checked_networks(), WHITELIST_FILE)
        except OSError as e:
            self.err(f"Could not save: {e}\n\nIf the file belongs to root, run: sudo chown $USER {CONFIG_FILE}")
            return
        self.status.setText("Settings saved")
        self.info("Saved. Smart Routing uses the new settings the next time a connection changes, "
                  "or press Apply now in Connection details.")
        self.refresh_dashboard()

    # ============================================================ Check and repair
    def _build_setup(self):
        layout = QVBoxLayout(self.setup_tab)
        layout.setContentsMargins(14, 8, 14, 10)
        intro = QLabel("Use this page if something is not working. Setup is safe to run again: "
                       "it keeps your settings and backs up any system file before replacing it.")
        intro.setWordWrap(True)
        layout.addWidget(intro)

        box, lay = card("Your system")
        self.system_table = make_table(["Item"], stretch_col=0)
        self.system_table.horizontalHeader().setVisible(False)
        lay.addWidget(self.system_table)
        layout.addWidget(box, 2)

        btns = QHBoxLayout()
        for text, fn in [
            ("Check again", self.check_system),
            ("Is it working?", self.verify_system),
            ("Preview setup", lambda: self.run_setup(dry_run=True, install_deps=False)),
            ("Repair: run setup again", lambda: self.run_setup(dry_run=False, install_deps=False)),
            ("Guided setup", self.open_wizard),
            ("Install missing software and set up", lambda: self.run_setup(dry_run=False, install_deps=True)),
        ]:
            b = QPushButton(text)
            b.clicked.connect(fn)
            btns.addWidget(b)
        layout.addLayout(btns)

        danger = QHBoxLayout()
        danger.addStretch(1)
        self.remove_btn = QPushButton("Remove Smart Routing from this computer...")
        self.remove_btn.setStyleSheet(
            f"QPushButton {{ color: {RED}; background: transparent; border: 1px solid {RED}; border-radius: 6px; padding: 6px 14px; }}"
            f"QPushButton:hover {{ background: {RED}; color: white; }}")
        self.remove_btn.setToolTip("Undo everything Setup did. Your settings are kept.")
        self.remove_btn.clicked.connect(self.remove_everything)
        danger.addWidget(self.remove_btn)
        layout.addLayout(danger)

        box, lay = card("Result")
        self.setup_output = QPlainTextEdit()
        self.setup_output.setReadOnly(True)
        self.setup_output.setPlaceholderText("Results of the buttons above appear here.")
        lay.addWidget(self.setup_output)
        layout.addWidget(box, 1)

    def _fill_system_table(self, res: dict):
        rows = []
        for d in res.get("dependencies", []):
            if d.get("ok"):
                rows.append((True, f"{d['name']} is installed"))
            elif d.get("optional"):
                rows.append((None, f"{d['name']} is not installed (optional: only for a proxy or the IPv6 fix)"))
            else:
                rows.append((False, f"{d['name']} is missing"))
        for f in res.get("files", []):
            rows.append((True, f"Installed: {f['path']}") if f.get("exists") else (False, f"Not installed yet: {f['path']}"))
        for e in res.get("config_errors", []):
            rows.append((False, f"Proxy settings: {e}"))
        rows.sort(key=lambda r: {False: 0, None: 1, True: 2}[r[0]])  # problems first
        t = self.system_table
        t.setRowCount(len(rows))
        for i, (ok, text) in enumerate(rows):
            t.setItem(i, 0, mark_item(ok, text))

    def check_system(self):
        try:
            cfg = Tun2SocksConfig.load(CONFIG_FILE)
            res = {
                "dependencies": check_dependencies(),
                "files": check_files(),
                "config_errors": cfg.validate(),
            }
            self._fill_system_table(res)
            self.setup_output.setPlainText(describe_check(res))
        except Exception as e:
            self.setup_output.setPlainText(f"Could not check system: {e}")

    def run_setup(self, dry_run=False, install_deps=False):
        args = cli_args("setup", "--json")
        if dry_run:
            args.append("--dry-run")
        if install_deps:
            args.append("--install-deps")
        self.status.setText("Running setup...")
        QApplication.processEvents()
        if dry_run:
            rc, out, err = run_cmd(args, timeout=180)
        else:
            rc, out, err = pkexec(args, timeout=600)
        self.setup_output.setPlainText(self._plain(out, err, describe_setup))
        self.open_advanced(self.setup_tab)
        self.check_system()
        self.setup_output.setPlainText(self._plain(out, err, describe_setup))
        self.refresh_dashboard()

    def remove_everything(self):
        rc, out, err = run_cmd(cli_args("uninstall", "--dry-run", "--json"), timeout=60)
        preview = self._plain(out, err, describe_setup).replace("Preview only. Nothing was changed.", "This will happen:")
        box = QMessageBox(self)
        box.setIcon(QMessageBox.Icon.Warning)
        box.setWindowTitle("Remove Smart Routing?")
        box.setText("Smart Routing will stop combining your connections and remove its system files. "
                    "Your computer goes back to normal internet. Your settings are kept, and you can set it up again later.")
        box.setDetailedText(preview)
        go = box.addButton("Remove", QMessageBox.ButtonRole.DestructiveRole)
        box.addButton(QMessageBox.StandardButton.Cancel)
        box.exec()
        if box.clickedButton() is not go:
            return
        rc, out, err = pkexec(cli_args("uninstall", "--json"), timeout=120)
        self.setup_output.setPlainText(self._plain(out, err, describe_setup))
        self.check_system()
        self.setup_output.setPlainText(self._plain(out, err, describe_setup))
        self.refresh_dashboard()

    def verify_system(self):
        rc, out, err = run_cmd(cli_args("verify", "--json"), timeout=60)
        self.setup_output.setPlainText(self._plain(out, err, describe_verify))

    # ============================================================ Activity
    def _build_logs(self):
        layout = QVBoxLayout(self.logs_tab)
        layout.setContentsMargins(14, 8, 14, 10)
        btns = QHBoxLayout()
        b = QPushButton("Refresh")
        b.clicked.connect(self.refresh_logs)
        btns.addWidget(b)
        self.logs_tech = QCheckBox("Show technical lines")
        self.logs_tech.toggled.connect(self.refresh_logs)
        btns.addWidget(self.logs_tech)
        btns.addStretch(1)
        b = QPushButton("Export diagnostics for a bug report")
        b.clicked.connect(self.export_diagnostics)
        btns.addWidget(b)
        layout.addLayout(btns)

        self.logs_table = make_table(["Time", "From", "What happened"], stretch_col=2)
        self.logs_table.setWordWrap(True)
        self.logs_table.verticalHeader().setSectionResizeMode(QHeaderView.ResizeMode.ResizeToContents)
        layout.addWidget(self.logs_table, 1)

    def refresh_logs(self):
        rc, out, err = run_cmd(cli_args("logs", "-n", "300"))
        entries = [e for e in map(describe_log_line, (out or "").splitlines()) if e]
        if not self.logs_tech.isChecked():
            # One row per routing run, and only when something changed.
            entries = group_log_entries([e for e in entries if not e["technical"]])
        entries = list(reversed(entries))[:200]  # newest first
        t = self.logs_table
        t.setRowCount(len(entries) or 1)
        if not entries:
            t.setItem(0, 2, QTableWidgetItem("Nothing has happened yet." if rc == 0 else (err or "Could not read the log.")))
            return
        for i, e in enumerate(entries):
            color = {"warn": AMBER, "error": RED}.get(e["level"])
            for c, v in enumerate([e["time"], e.get("source", ""), e["text"]]):
                it = QTableWidgetItem(v)
                if c == 2:
                    it.setToolTip(v)
                if color:
                    it.setForeground(QColor(color))
                t.setItem(i, c, it)

    def export_diagnostics(self):
        path, _ = QFileDialog.getSaveFileName(self, "Export diagnostics", str(Path.home() / "smart-routing-diagnostics.json"), "JSON (*.json)")
        if not path:
            return
        try:
            cfg = Tun2SocksConfig.load(CONFIG_FILE)
            v = verify_system(cfg, WEIGHTS_FILE)
            c = {
                "dependencies": check_dependencies(),
                "files": check_files(),
                "config_errors": cfg.validate(),
            }
            s = get_status_data(CONFIG_FILE, WEIGHTS_FILE)
            data = {"verify": v, "check": c, "status": s}
            Path(path).write_text(json.dumps(data, indent=2, default=str))
            self.info(f"Diagnostics saved to {path}")
        except Exception as e:
            self.err(f"Could not export diagnostics: {e}")

    # ============================================================ refresh and actions
    def _on_page_shown(self, w: QWidget):
        if w is self.dashboard:
            self.refresh_checks()
        elif w is self.setup_tab:
            self.check_system()
        elif w is self.logs_tab:
            self.refresh_logs()

    def refresh_dashboard(self):
        try:
            data = get_status_data(CONFIG_FILE, WEIGHTS_FILE)
        except Exception as e:
            self.status.setText(f"Could not read the status: {e}")
            return
        try:
            self._weights = load_weights(WEIGHTS_FILE)
        except Exception:
            self._weights = {}

        links = ip_json("link", "show")
        addrs = ip_json("-4", "addr", "show")
        defaults = ip_json("-4", "route", "show", "default")
        addr_map = {}
        for a in addrs:
            ips = [i.get("local") for i in a.get("addr_info", []) if i.get("family") == "inet" and i.get("local")]
            addr_map[a.get("ifname")] = ", ".join(ips)
        gw_map = {}
        for r in defaults:
            if r.get("dev") and r.get("gateway"):
                gw_map.setdefault(r["dev"], r["gateway"])
        rows = []
        for l in links:
            ifn = l.get("ifname")
            if not ifn or ifn == "lo":
                continue
            rows.append([ifn, l.get("operstate", ""), addr_map.get(ifn, ""), gw_map.get(ifn, ""), "", str(self._weights.get(ifn, ""))])

        self._data, self._rows = data, rows
        routes_raw = run_cmd(["ip", "-4", "route", "show", "default"])[1]
        self._update_details(data, rows, addr_map, routes_raw)
        self._update_home(data, rows)
        self.status.setText("Up to date")

    def fix_ipv6(self):
        rc, out, err = pkexec(cli_args("ipv6", "fix"))
        self._show_cmd_result("Fix IPv6", rc, out, err)
        self.refresh_dashboard()

    def preview_apply(self):
        try:
            cfg = Tun2SocksConfig.load(CONFIG_FILE)
            res = apply_current(cfg, weights_path=WEIGHTS_FILE, dry_run=True)
            plan = res.get("plan", {})
            lines = ["Preview only. Nothing was changed.", ""]
            ups = plan.get("uplinks", [])
            if ups:
                lines.append("These connections would share traffic:")
                lines += [f"  {friendly_name(u.get('name', ''))} ({u.get('weight', 1)}×)" for u in ups]
            else:
                lines.append("No connection is ready to share.")
            for w in plan.get("warnings", []):
                lines += ["", w]
            text = "\n".join(lines)
        except Exception as e:
            text = f"Could not preview: {e}"
        self.info(text)

    def apply_multipath(self):
        rc, out, err = pkexec(cli_args("apply", "--json"))
        self._show_cmd_result("Apply", rc, out, err)
        self.refresh_dashboard()

    def service_action(self, action):
        rc, out, err = pkexec(cli_args("service", action))
        self._show_cmd_result(f"Proxy tunnel {action}", rc, out, err)
        self.refresh_dashboard()

    def info(self, msg):
        QMessageBox.information(self, "Smart Routing", str(msg))

    def err(self, msg):
        QMessageBox.critical(self, "Smart Routing", str(msg))

    @staticmethod
    def _plain(out: str, err: str, describe) -> str:
        """Plain-English text from CLI JSON. Falls back to the raw text."""
        try:
            return describe(json.loads(out))
        except Exception:
            return (err or out or "No answer. Try again.").strip()

    def _show_cmd_result(self, title, rc, out, err):
        if rc == 0:
            self.status.setText(f"{title}: done")
            self.info(f"{title}: done.")
        else:
            self.status.setText(f"{title}: failed")
            self.err(f"{title} failed.\n\n{(err or out).strip()[:1500] or 'No details.'}")


def main():
    app = QApplication(sys.argv)
    app.setApplicationName("Smart Routing")
    app.setDesktopFileName("smart-routing")
    w = Main()
    w.show()
    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())
