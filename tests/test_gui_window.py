"""The window must be freely resizable. A tall page once locked its height at about 1000 px."""
import os

import pytest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
pytest.importorskip("PyQt6")

from PyQt6.QtWidgets import QApplication, QScrollArea  # noqa: E402

from smart_routing_gui import app as gui  # noqa: E402


@pytest.fixture(scope="module")
def qapp():
    return QApplication.instance() or QApplication([])


@pytest.fixture
def win(qapp, monkeypatch):
    monkeypatch.setattr(gui.networks_mod, "saved_networks", lambda: [])
    monkeypatch.setattr(gui, "pkexec", lambda args, timeout=120: (0, "ok", ""))
    w = gui.Main()
    w.show()
    qapp.processEvents()
    return w


def test_the_window_can_be_made_much_shorter_than_it_opens(win, qapp):
    for height in (900, 700, 600, 520, gui.MIN_WINDOW[1]):
        win.resize(1000, height)
        qapp.processEvents()
        assert win.height() == height, f"asked for {height}, got {win.height()}"


def test_the_smallest_size_fits_a_small_laptop_screen():
    assert gui.MIN_WINDOW[1] <= 600 and gui.MIN_WINDOW[0] <= 800   # a 1366x768 screen has about 700 px free


def test_it_cannot_be_made_unusably_small(win, qapp):
    win.resize(200, 100)
    qapp.processEvents()
    assert (win.width(), win.height()) >= gui.MIN_WINDOW


def test_no_page_forces_the_window_taller_than_the_floor(win):
    # This is the root cause: the Settings page alone wanted about 920 px.
    for page, _title in win.ADV_PAGES:
        assert win._page_frames[page].minimumSizeHint().height() < gui.MIN_WINDOW[1], page
    assert win.minimumSizeHint().height() <= gui.MIN_WINDOW[1]


def test_every_advanced_page_scrolls(win):
    for page, _title in win.ADV_PAGES:
        frame = win._page_frames[page]
        assert isinstance(frame, QScrollArea) and frame.widgetResizable() and frame.widget() is page


def test_a_short_window_can_still_reach_everything_on_settings(win, qapp):
    win.resize(1000, gui.MIN_WINDOW[1])
    win.open_advanced(win.config_tab)
    qapp.processEvents()
    bar = win._page_frames[win.config_tab].verticalScrollBar()
    assert bar.maximum() > 200          # there is a lot more below, and a bar to reach it
    bar.setValue(bar.maximum())
    assert bar.value() == bar.maximum()


def test_a_taller_window_needs_less_scrolling(win, qapp):
    # (The offscreen test screen is only 800 px tall, so compare two sizes instead of expecting zero.)
    win.open_advanced(win.config_tab)
    bar = win._page_frames[win.config_tab].verticalScrollBar()
    win.resize(1000, gui.MIN_WINDOW[1])
    qapp.processEvents()
    short = bar.maximum()
    win.resize(1000, 790)
    qapp.processEvents()
    assert bar.maximum() < short


def test_page_navigation_still_returns_the_real_page(win):
    for page, title in win.ADV_PAGES:
        win.open_advanced(page)
        assert win.current_page() is page and win.adv_title.text() == title
    win.show_home()
    assert win.current_page() is win.home
