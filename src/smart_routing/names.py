"""Readable names for network adapters."""
from __future__ import annotations

import re
from collections import Counter


def is_wifi_name(ifname: str) -> bool:
    """True for built-in Wi-Fi and for a second adapter such as a USB dongle."""
    return ifname.startswith(("wlan", "wlo", "wlp", "wls", "wlx"))


def is_mobile_name(ifname: str) -> bool:
    return ifname.startswith(("wwan", "wwo", "wwp", "wws", "wwx"))


def friendly_name(ifname: str, tun_if: str = "tun0") -> str:
    """Turn a technical adapter name into a name a person can read."""
    if not ifname:
        return ""
    if ifname == tun_if or ifname.startswith("tun"):
        return "Proxy tunnel"
    if ifname.startswith("bnep"):
        return "Bluetooth"
    if is_wifi_name(ifname):
        return "Wi-Fi"
    # Predictable names end in the USB port path: enp5s0f3u1 or enp5s0f3u1i1 (port 1, interface 1).
    if ifname.startswith("usb") or re.search(r"u\d+(i\d+)?$", ifname):
        return "Phone (USB)"
    if is_mobile_name(ifname):
        return "Mobile broadband"
    if ifname.startswith(("eno", "enp", "ens", "enx", "end", "eth")):
        return "Ethernet"
    return ifname


def display_names(
    ifnames: list[str],
    ssids: dict[str, str] | None = None,
    tun_if: str = "tun0",
) -> dict[str, str]:
    """Names for a set of connections.

    One Wi-Fi stays "Wi-Fi". Two Wi-Fi connections use their network names,
    for example "Wi-Fi (Home)" and "Wi-Fi (Phone)". Without a network name
    they become "Wi-Fi 1" and "Wi-Fi 2".
    """
    ssids = ssids or {}
    bases = {n: friendly_name(n, tun_if) for n in ifnames}
    counts = Counter(bases.values())
    draft: list[tuple[str, str]] = []
    for name in ifnames:
        base = bases[name]
        if counts[base] < 2:
            draft.append((name, base))
            continue
        ssid = (ssids.get(name) or "").strip()
        draft.append((name, f"{base} ({ssid})" if ssid else base))
    label_counts = Counter(label for _, label in draft)
    seen: dict[str, int] = {}
    out: dict[str, str] = {}
    for name, label in draft:
        if label_counts[label] == 1:
            out[name] = label
            continue
        seen[label] = seen.get(label, 0) + 1
        out[name] = f"{label} {seen[label]}"
    return out
