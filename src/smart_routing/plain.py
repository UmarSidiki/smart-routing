"""Plain-English summaries of setup, check and verify results.

The CLI keeps its JSON output. The GUI uses these functions so a person never
has to read JSON.
"""
from __future__ import annotations

import re

from .names import friendly_name

_STEP_NAMES = {
    "os": "Detect your system",
    "deps": "Required software",
    "tun2socks": "Proxy tunnel program (tun2socks)",
    "config.env": "Proxy settings file",
    "whitelist.txt": "Known proxy networks list",
    "weights": "Connection shares file",
    "smart_multipath": "Sharing script",
    "dispatcher_90": "Network change hook",
    "sysctl": "System network settings",
    "tun2socks_service": "Proxy tunnel service",
    "dispatcher_99": "Proxy auto-detect hook",
    "cli_launcher": "Command line tool",
    "daemon_unit": "Background service",
    "background_service": "Background service",
    "notify_path": "Alert watcher",
    "notify_service": "Alert sender",
    "alerts": "Desktop alerts",
    "program_files": "Protected copy of the program",
    "helper": "Permission helper",
    "polkit_policy": "Permission message",
    "systemctl": "Reload system services",
    "service_enable": "Turn on the background service",
    "service_restart": "Start the background service",
    "sysctl --system": "Apply network settings",
    "smart-multipath": "Start sharing",
    "routes": "Smart Routing's routes",
    "smart-multipath.sh": "Sharing script",
    "smart-routing": "Command line tool",
    "90-smart-multipath": "Network change hook",
    "99-multipath.conf": "System network settings",
    "smart-multipath.weights": "Connection shares file",
    "switch_dir": "Main switch setting",
}

_STATUS_WORDS = {
    "ok": "done",
    "installed": "installed",
    "created": "created",
    "patched": "updated",
    "unchanged": "already fine",
    "would-install": "would be installed",
    "would-create": "would be created",
    "would-patch": "would be updated",
    "would-run": "would run",
    "manual": "you need to do this yourself",
    "skipped": "not needed",
    "removed": "removed",
    "stopped": "stopped",
    "later": "will start at your next login",
    "would-stop": "would be stopped",
    "restored": "your original put back",
    "unpatched": "Smart Routing's lines removed",
    "would-remove": "would be removed",
    "would-restore": "your original would be put back",
    "would-unpatch": "Smart Routing's lines would be removed",
    "needs-manual-review": "needs a manual look",
    "failed": "failed",
}

_FAILED = {"failed"}
_ATTENTION = {"manual", "needs-manual-review"}


def describe_setup(res: dict) -> str:
    """Turn the result of `smart-routing setup` into a short plain report."""
    if res.get("error"):
        return f"Setup could not start.\n\n{res['error']}"

    dry = res.get("dry_run")
    steps = [r for r in res.get("results", []) if r.get("name") != "os"]
    failed = [r for r in steps if r.get("status") in _FAILED]
    attention = [r for r in steps if r.get("status") in _ATTENTION]

    if res.get("removed"):
        head = ("Preview only. Nothing was changed." if dry else
                "Smart Routing was removed. Your computer is on normal internet." if not failed else
                "Removing did not finish. Something failed.")
    elif failed:
        head = "Setup did not finish. Something failed."
    elif attention:
        head = "Setup is done, but one thing needs you."
    elif dry:
        head = "Preview only. Nothing was changed."
    else:
        head = "Setup is done."

    lines = [head, ""]
    for r in steps:
        name = _step_name(r)
        word = _STATUS_WORDS.get(r.get("status", ""), r.get("status", ""))
        lines.append(f"  {name}: {word}")

    for r in failed + attention:
        detail = (r.get("detail") or "").strip()
        if detail:
            lines += ["", f"{_step_name(r)}: {detail}"]

    if res.get("note"):
        lines += ["", res["note"]]
    deps = res.get("dependencies", [])
    missing = [d["name"] for d in deps if not d.get("ok") and not d.get("optional")]
    optional = [d["name"] for d in deps if not d.get("ok") and d.get("optional")]
    if missing:
        lines += ["", "Missing software: " + ", ".join(missing)]
    if optional:
        lines += ["", "Optional, not installed: " + ", ".join(optional) + ". You only need these for a proxy or the IPv6 fix."]
    return "\n".join(lines)


def _step_name(r: dict) -> str:
    name = r.get("name", "")
    # The sysctl file and the sysctl reload share one key. Tell them apart by status.
    if name == "sysctl" and r.get("status") in {"ok", "failed", "would-run"}:
        return "Apply network settings"
    return _STEP_NAMES.get(name, name)


_EVENT_SENTENCES = {
    "proxy-connected": "Your proxy is connected. Its internet is being shared.",
    "proxy-not-found": "You joined the proxy's network, but the proxy did not answer. Check that the proxy is running.",
    "proxy-no-gateway": "You joined the proxy's network, but the proxy's address could not be found.",
    "proxy-disconnected": "Your proxy was disconnected.",
}


def describe_event(event: dict | None) -> str:
    """One plain sentence for the last proxy event, or an empty string."""
    if not event:
        return ""
    return _EVENT_SENTENCES.get(event.get("name", ""), "")


def paused_sentence(label: str) -> str:
    """The one sentence for a connection that has no internet and was paused."""
    return f"{label} has no internet right now, so it is paused."


def describe_alert_result(res: dict) -> str:
    """Say honestly what happened when an alert was sent."""
    result = res.get("result", "")
    if result == "shown":
        if res.get("do_not_disturb") == "on":
            return "We sent the alert, but Do Not Disturb is on, so your desktop is probably hiding it. The app still shows it."
        return "We sent the alert. If you did not see it, your desktop may be hiding alerts."
    if result == "no-server":
        return "Your desktop has no alert program running, so alerts cannot be shown. The app still shows everything."
    if result == "failed":
        return "Your desktop did not accept the alert. The app still shows everything."
    if result == "off":
        return "Desktop alerts are turned off in Settings."
    return "Nothing new to tell you."


def describe_check(res: dict) -> str:
    """Turn the result of `smart-routing check` into a short plain report."""
    lines = []
    missing = [d for d in res.get("dependencies", []) if not d.get("ok") and not d.get("optional")]
    absent = [f for f in res.get("files", []) if not f.get("exists") and not f.get("optional")]
    errors = res.get("config_errors", [])
    pf = res.get("program_files", "")

    if not missing and not absent and not errors and pf not in ("missing", "outdated"):
        return "Everything looks fine. All required software and files are in place."

    if missing:
        lines.append("Missing software:")
        lines += [f"  {d['name']}" for d in missing]
    if absent:
        lines += ["", "Not installed yet (setup will add these):"]
        lines += [f"  {f['path']}" for f in absent]
    if errors:
        lines += ["", "Problems in your proxy settings:"]
        lines += [f"  {e}" for e in errors]
    if pf == "missing":
        lines += ["", "The protected copy of the program is not installed yet. Setup will add it."]
    elif pf == "outdated":
        lines += ["", "The protected copy of the program is out of date. Run Setup again to update it."]
    return "\n".join(lines).strip()


def describe_verify(res: dict) -> str:
    """Turn the result of `smart-routing verify` into a short plain report."""
    checks = res.get("checks", [])
    bad = [c for c in checks if not c.get("ok")]
    if not bad:
        return "Yes, it is working. Your computer is sharing connections the way Smart Routing planned."
    lines = ["Not everything matches the plan.", ""]
    for c in bad:
        lines.append(f"  {_verify_name(c.get('name', ''))}")
    lines += ["", "Press Fix it on the Home screen, or open Check and repair and run setup again."]
    return "\n".join(lines)


def _verify_name(name: str) -> str:
    table = {
        "rp_filter.all==2": "A network safety setting is not set for sharing",
        "rp_filter.default==2": "A network safety setting is not set for sharing",
        "fib_multipath_hash_policy==1": "Sharing is not set to work per connection",
        "config valid": "Your proxy settings have a mistake",
        "metric10 multipath": "The shared route is missing or incomplete",
        "metric10 single default": "The main route is missing",
        "metric10 absent when no uplinks": "A leftover route exists with no connection behind it",
        "proxy route avoids tun": "Traffic to your proxy would loop through the tunnel",
        "proxy host route present": "The route that protects your proxy connection is missing",
    }
    return table.get(name, name)


# ---------- activity log ----------

_LOG_RE = re.compile(r"^\w{3}\s+\d+\s+(\d{2}:\d{2}:\d{2})\s+\S+\s+([\w.-]+)(?:\[\d+\])?:\s*(.*)$")


def _names(text: str) -> str:
    """'enp5s0f3u1(via 10.0.0.1,w=1) tun0(dev,w=2)' -> 'Phone (USB), Proxy tunnel (share 2)'."""
    out = []
    for name, w in re.findall(r"([\w.-]+)\([^)]*?w=(\d+)\)", text):
        out.append(friendly_name(name) + (f" (share {w})" if w != "1" else ""))
    return ", ".join(out)


def describe_log_line(line: str) -> dict | None:
    """Turn one journal line into {time, text, level, technical}. None for blank lines.

    level is "info", "warn" or "error". technical lines (raw routes, duplicate
    runs) are hidden unless the user asks for them.
    """
    line = line.rstrip()
    if not line.strip() or line.startswith("-- "):
        return None
    m = _LOG_RE.match(line)
    if not m:
        return {"time": "", "text": line, "level": "info", "technical": True}
    time, tag, msg = m.groups()
    level = "warn" if re.search(r"warn|could not|fail", msg, re.I) else "info"
    if re.search(r"error|not running", msg, re.I):
        level = "error" if "error" in msg.lower() else "warn"
    technical = False
    text = msg

    if msg.startswith("route:"):
        technical = True
    elif msg.startswith("Another instance running"):
        technical = True
        text = "Skipped a duplicate run."
    elif msg.startswith("Pinned "):
        mm = re.match(r"Pinned ([\d.]+)/32 (?:via \S+ )?dev (\S+)", msg)
        if mm:
            text = f"Protected the proxy: traffic to {mm.group(1)} always goes over {friendly_name(mm.group(2))}."
    elif msg.startswith("Excluding "):
        mm = re.match(r"Excluding (\S+)", msg)
        if mm:
            text = f"{friendly_name(mm.group(1))} is kept for the proxy, so it is not shared."
    elif msg.startswith("Installed multipath default"):
        text = "Sharing across: " + (_names(msg) or msg.split(":", 1)[-1].strip()) + "."
    elif msg.startswith("Installed single default"):
        mm = re.search(r"dev (\S+)|via (\S+)$", msg)
        dev = mm.group(1) or mm.group(2) if mm else ""
        text = f"Only one connection is available: {friendly_name(dev)}."
    elif msg.startswith("No active uplinks"):
        text = "No connection to share."
        level = "warn"
    elif msg.startswith("Skipping ") and "switched off" in msg:
        mm = re.match(r"Skipping (\S+)", msg)
        text = f"{friendly_name(mm.group(1)) if mm else ''} is switched off."
    elif msg.startswith("Removed stale"):
        text = "The proxy is gone, so its protection was removed."

    source = "Proxy" if "tun2socks" in tag else "Smart Routing"
    return {"time": time, "text": text, "level": level, "technical": technical, "source": source}


def group_log_entries(entries: list[dict]) -> list[dict]:
    """Merge the lines one routing run writes (same second, same source) into one entry,
    then drop runs that say exactly what the run before said.

    Input is oldest first. Output is oldest first.
    """
    groups: list[dict] = []
    for e in entries:
        g = groups[-1] if groups else None
        if g and g["time"] == e["time"] and g.get("source") == e.get("source") and e["time"]:
            if e["text"] not in g["parts"]:
                g["parts"].append(e["text"])
            if e["level"] in ("warn", "error") and g["level"] == "info":
                g["level"] = e["level"]
            if e["level"] == "error":
                g["level"] = "error"
        else:
            groups.append({"time": e["time"], "source": e.get("source", ""), "level": e["level"],
                           "parts": [e["text"]], "technical": e.get("technical", False)})
    out: list[dict] = []
    for g in groups:
        # The sharing sentence is the headline of a run, so it goes first.
        g["parts"].sort(key=lambda t: 0 if t.startswith(("Sharing across", "Only one", "No connection")) else 1)
        g["text"] = " ".join(g["parts"])
        if out and out[-1]["text"] == g["text"] and out[-1]["source"] == g["source"]:
            out[-1] = g  # same as before: keep only the newest time
            continue
        out.append(g)
    return out
