"""Readable names for network adapters."""
from __future__ import annotations

import re


def friendly_name(ifname: str, tun_if: str = "tun0") -> str:
    """Turn a technical adapter name into a name a person can read."""
    if not ifname:
        return ""
    if ifname == tun_if or ifname.startswith("tun"):
        return "Phone tunnel"
    if ifname.startswith(("wlan", "wlp")):
        return "Wi-Fi"
    if ifname.startswith("usb") or re.search(r"u\d+$", ifname):
        return "Phone (USB)"
    if ifname.startswith("wwan"):
        return "Mobile broadband"
    if ifname.startswith(("eno", "enp", "ens", "eth")):
        return "Ethernet"
    return ifname
