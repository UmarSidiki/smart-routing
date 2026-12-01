#!/usr/bin/env python3
"""Render the app's main screens to docs/images using made-up sample data.

A tool for the README, not a test. It never reads your real settings or networks, so the images are
safe to publish:  QT_QPA_PLATFORM=offscreen python scripts/screenshots.py
"""
import os
import sys
import tempfile
import time
from pathlib import Path

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "src"))

from PyQt6.QtWidgets import QApplication  # noqa: E402

from smart_routing_gui import app as gui  # noqa: E402

OUT = ROOT / "docs" / "images"

SAMPLE = {
    "enabled": True,
    "plan": {
        "uplinks": [{"name": "wlan0", "weight": 1, "gateway": "192.168.1.1"},
                    {"name": "tun0", "weight": 1, "gateway": None, "dev_only": True}],
        "switched_off": [], "unhealthy": [], "warnings": [],
        "tun_up": True, "proxy_ip": "192.168.42.129", "proxy_underlying": "enp0s20f0u1",
    },
    "default_routes": [{"metric": 10}],
    "config": {"tun_interface": "tun0"},
    "last_event": None,
}
ROWS = [
    ["wlan0", "UP", "", "192.168.1.1", "", ""],
    ["enp0s20f0u1", "UP", "", "192.168.42.129", "", ""],
    ["tun0", "UNKNOWN", "", "", "", ""],
]
NETWORKS = [
    {"name": "Home Wi-Fi", "kind": "Wi-Fi", "device": "wlan0", "active": True},
    {"name": "Wired connection 2", "kind": "Cable", "device": "enp0s20f0u1", "active": True},
    {"name": "Cafe Wi-Fi", "kind": "Wi-Fi", "device": "", "active": False},
    {"name": "Hotel Wi-Fi", "kind": "Wi-Fi", "device": "", "active": False},
]


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    tmp = Path(tempfile.mkdtemp())
    gui.CONFIG_FILE = str(tmp / "config.env")          # sample settings, not yours
    gui.WHITELIST_FILE = str(tmp / "whitelist.txt")
    (tmp / "whitelist.txt").write_text("Wired connection 2\n")
    gui.SETUP_MARKER = __file__
    gui.networks_mod.saved_networks = lambda: [dict(n) for n in NETWORKS]
    app = QApplication(sys.argv)
    win = gui.Main()
    win.resize(1000, 640)
    win.show()
    for _ in range(40):                                  # let the first background refresh finish
        app.processEvents()
        time.sleep(0.05)
    win.timer.stop()
    win.traffic_timer.stop()
    win._update_home(SAMPLE, ROWS)
    for _ in range(10):
        app.processEvents()
        time.sleep(0.05)
    win.grab().save(str(OUT / "home.png"))
    win.resize(1000, 700)
    win.load_config_editor()
    win.open_advanced(win.config_tab)
    for _ in range(10):
        app.processEvents()
        time.sleep(0.05)
    win.grab().save(str(OUT / "settings.png"))
    print("wrote", sorted(p.name for p in OUT.glob("*.png")))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
