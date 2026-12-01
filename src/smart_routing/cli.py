from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

from . import __version__
from .config import DEFAULT_CONFIG_FILE, DEFAULT_WEIGHTS_FILE, DISABLED_FLAG, Tun2SocksConfig, detect_proxy, load_weights, save_weights
from .diagnostics import check_dependencies, check_files, verify_system
from .discovery import build_route_plan
from . import ipv6 as ipv6_mod
from . import notify as notify_mod
from . import program_files
from . import state_file
from . import speedtest as speed_mod
from .installer import run_setup, uninstall
from .logging_utils import setup_logging
from .privileges import is_root, run_privileged
from .routing import apply_current
from .status import get_status_data


def _jprint(data):
    print(json.dumps(data, indent=2, default=str))


def cmd_status(args):
    data = get_status_data(args.config, args.weights)
    if args.json:
        _jprint(data)
    else:
        cfg = data["config"]
        plan = data["plan"]
        print(f"tun2socks: {data['tun2socks']}")
        print(f"proxy: {cfg.get('proxy_type')}://{cfg.get('proxy_ip')}:{cfg.get('proxy_port')} tun={cfg.get('tun_interface')}")
        print(f"proxy route: {data['proxy_route']}")
        print("default routes:")
        subprocess.call(["ip", "-4", "route", "show", "default"])
        print("plan:")
        for a in plan.get("actions", []):
            print(f" - {a}")
        for w in plan.get("warnings", []):
            print(f" ! {w}")


def cmd_check(args):
    cfg = Tun2SocksConfig.load(args.config)
    data = {
        "dependencies": check_dependencies(),
        "files": check_files(),
        "config_errors": cfg.validate(),
        "program_files": program_files.state(),
        "os_release": Path("/etc/os-release").read_text(errors="ignore") if Path("/etc/os-release").exists() else "",
    }
    if args.json:
        _jprint(data)
    else:
        for d in data["dependencies"]:
            mark = "OK" if d["ok"] else "MISS"
            print(f"[{mark}] {d['name']} {d.get('path','')}")
        for f in data["files"]:
            mark = "OK" if f["exists"] else "MISS"
            print(f"[{mark}] {f['path']}")
        if data["config_errors"]:
            for e in data["config_errors"]:
                print(f"[ERR] {e}")
        if data["program_files"] in ("missing", "outdated"):
            print(f"[MISS] protected copy of the program ({data['program_files']})")


def cmd_apply(args):
    cfg = Tun2SocksConfig.load(args.config)
    errors = cfg.validate()
    if errors:
        msg = {"ok": False, "errors": errors}
        _jprint(msg) if args.json else print("\n".join(errors))
        return 1
    plan = build_route_plan(cfg, args.weights)
    if args.dry_run:
        data = {"ok": True, "dry_run": True, "plan": plan.to_dict()}
        _jprint(data) if args.json else print(json.dumps(data, indent=2))
        return 0
    if not is_root():
        argv = [sys.executable, "-m", "smart_routing.cli", "apply", "--config", args.config, "--weights", args.weights]
        if args.json:
            argv.append("--json")
        return run_privileged(argv, gui=False)
    res = apply_current(cfg, args.weights)
    _jprint(res) if args.json else print(json.dumps(res, indent=2))
    return 0 if res.get("ok") else 1


def cmd_verify(args):
    cfg = Tun2SocksConfig.load(args.config)
    res = verify_system(cfg)
    _jprint(res) if args.json else print(json.dumps(res, indent=2))
    return 0 if res.get("ok") else 1


def cmd_setup(args):
    if not args.dry_run and not is_root():
        argv = [sys.executable, "-m", "smart_routing.cli", "setup"]
        if args.install_deps:
            argv.append("--install-deps")
        if args.no_phone:
            argv.append("--no-phone")
        if args.json:
            argv.append("--json")
        return run_privileged(argv, gui=False)
    res = run_setup(install_deps=args.install_deps, dry_run=args.dry_run, phone=not args.no_phone)
    _jprint(res) if args.json else print(json.dumps(res, indent=2))
    return 0 if res.get("ok") else 1


def cmd_weights(args):
    if args.action == "get":
        w = load_weights(args.weights)
        _jprint(w) if args.json else print(json.dumps(w, indent=2))
        return 0
    if args.action == "set":
        if not args.iface or not args.value:
            print("iface and value required", file=sys.stderr)
            return 2
        from .shares import parse_assignments

        # Check the input first, so a typo never asks for a password.
        try:
            wanted = parse_assignments([f"{args.iface}={args.value}"])
        except ValueError as e:
            print(e, file=sys.stderr)
            return 2
        if not is_root() and Path(args.weights).exists() and not os.access(args.weights, os.W_OK):
            argv = [sys.executable, "-m", "smart_routing.cli", "weights", "set", args.iface, str(args.value), "--weights", args.weights]
            return run_privileged(argv, gui=False)
        w = load_weights(args.weights)
        w.update(wanted)  # 0 switches the connection off
        save_weights(w, args.weights)
        _jprint(w) if args.json else print(json.dumps(w, indent=2))
        return 0
    return 2


def cmd_service(args):
    if args.action == "status":
        p = subprocess.run(["systemctl", "status", "tun2socks.service", "--no-pager", "-n", "30"], text=True)
        return p.returncode
    if not is_root():
        argv = [sys.executable, "-m", "smart_routing.cli", "service", args.action]
        return run_privileged(argv, gui=False)
    p = subprocess.run(["systemctl", args.action, "tun2socks.service"], text=True)
    if args.action in {"start", "restart"}:
        subprocess.run(["/usr/local/bin/smart-multipath.sh"], text=True)
    elif args.action == "stop":
        subprocess.run(["/usr/local/bin/smart-multipath.sh"], text=True)
    return p.returncode


def cmd_switch(args):
    """Switch one connection on or off, then apply. One password prompt."""
    if not is_root():
        argv = [sys.executable, "-m", "smart_routing.cli", "switch", args.iface, args.state,
                "--config", args.config, "--weights", args.weights]
        return run_privileged(argv, gui=False)
    w = load_weights(args.weights)
    if args.state == "off":
        w[args.iface] = 0
    elif w.get(args.iface, 1) == 0:
        w[args.iface] = 1
    else:
        w.setdefault(args.iface, 1)
    save_weights(w, args.weights)
    res = apply_current(Tun2SocksConfig.load(args.config), args.weights)
    print(json.dumps(res, indent=2, default=str) if args.json else f"{args.iface} is now {args.state}.")
    return 0 if res.get("ok") else 1


def cmd_power(args):
    """The main switch. `off`: back to normal internet. `on`: combine again. Stays after reboot."""
    turn_on = args.cmd == "on"
    if not is_root():
        argv = [sys.executable, "-m", "smart_routing.cli", args.cmd, "--config", args.config, "--weights", args.weights]
        return run_privileged(argv, gui=False)
    flag = Path(DISABLED_FLAG)
    if turn_on:
        flag.unlink(missing_ok=True)
    else:
        flag.parent.mkdir(parents=True, exist_ok=True)
        flag.write_text("Smart Routing was turned off with `smart-routing off`.\n")
    res = apply_current(Tun2SocksConfig.load(args.config), args.weights)
    print("Smart Routing is on. Your connections are being combined." if turn_on
          else "Smart Routing is off. Your computer is back to normal internet.")
    return 0 if res.get("ok") else 1


def cmd_uninstall(args):
    """Remove everything Setup installed. Your settings in your home folder are kept."""
    if not args.dry_run and not is_root():
        argv = [sys.executable, "-m", "smart_routing.cli", "uninstall", "--config", args.config]
        if args.json:
            argv.append("--json")
        return run_privileged(argv, gui=False)
    from .plain import describe_setup  # load now: uninstall may remove the code we run from

    cfg = Tun2SocksConfig.load(args.config)
    res = uninstall(dry_run=args.dry_run, proxy_ip=cfg.proxy_ip or None)
    if args.json:
        _jprint(res)
    else:
        print(describe_setup(res))
    return 0 if res.get("ok") else 1


def cmd_shares(args):
    """Set one or more shares, then apply. One password prompt for all of them."""
    from .shares import parse_assignments

    try:
        wanted = parse_assignments(args.pairs)
    except ValueError as e:
        print(e, file=sys.stderr)
        return 2
    if not wanted:
        print("Nothing to set. Example: smart-routing shares eno1=3 tun0=1", file=sys.stderr)
        return 2
    if not is_root():
        argv = [sys.executable, "-m", "smart_routing.cli", "shares", *args.pairs,
                "--config", args.config, "--weights", args.weights]
        if args.json:
            argv.append("--json")
        return run_privileged(argv, gui=False)
    w = load_weights(args.weights)
    w.update(wanted)
    save_weights(w, args.weights)
    res = apply_current(Tun2SocksConfig.load(args.config), args.weights)
    if args.json:
        _jprint({"ok": res.get("ok"), "shares": w, "apply": res})
    else:
        print("Shares now: " + ", ".join(f"{k}={v}" for k, v in sorted(w.items())))
    return 0 if res.get("ok") else 1


def cmd_proxy(args):
    found = detect_proxy()
    if args.json:
        _jprint({"found": found})
    elif found:
        print(f"Found a proxy: {found['type']}://{found['ip']}:{found['port']} on {found['tun_interface']}")
    else:
        print("No proxy is running. That is fine. Smart Routing works without one.")
    return 0


def cmd_speedtest(args):
    cfg = Tun2SocksConfig.load(args.config)
    url = args.url or cfg.speedtest_url
    seconds = speed_mod.QUICK_SECONDS if args.quick else args.seconds
    if args.iface:
        names = [args.iface]
    else:
        plan = build_route_plan(cfg, args.weights)
        names = [u.name for u in plan.uplinks]
    results = []
    for n in names:
        r = speed_mod.probe(n, url, seconds)
        r["verdict"] = speed_mod.verdict(r)
        results.append(r)
    combined = None
    if args.combined or (not args.iface and len(names) > 1):
        combined = speed_mod.test_combined(url, seconds)
    if args.json:
        _jprint({"connections": results, "combined": combined})
    else:
        print(speed_mod.describe_speed(results, combined))
    return 0 if any(r.get("ok") for r in results) or (combined or {}).get("ok") else 1


def cmd_ipv6(args):
    cfg = Tun2SocksConfig.load(args.config)
    plan = build_route_plan(cfg, args.weights).to_dict()
    risk = ipv6_mod.check(plan)
    if args.action == "check":
        data = {"risk": risk}
        _jprint(data) if args.json else print(
            "Some sites may skip your proxy (IPv6 on %s)." % risk["connection"] if risk else "No IPv6 problem found."
        )
        return 0
    if not risk:
        print("No IPv6 problem found.")
        return 0
    if not is_root():
        return run_privileged([sys.executable, "-m", "smart_routing.cli", "ipv6", "fix"], gui=False)
    ok, msg = ipv6_mod.fix(risk["connection"], risk["interface"])
    print(msg)
    return 0 if ok else 1


def _is_hook_context() -> bool:
    """These commands are for the proxy hook, which runs as root. Say so and refuse otherwise."""
    if is_root():
        return True
    print("This command is for the proxy hook, which runs as root.", file=sys.stderr)
    return False


def cmd_phone_address(args):
    """Record the proxy's address for the tunnel service. Called by the proxy hook, as root."""
    if not _is_hook_context():
        return 1
    if not state_file.record_phone_address(args.ip):
        print(f"Not a plain IPv4 address: {args.ip}", file=sys.stderr)
        return 2
    return 0


def cmd_notify(args):
    """Show a desktop alert for the newest proxy event, or send a test alert.

    Runs as the user, from the user's session. The alert user service calls it.
    """
    from .plain import describe_alert_result

    if args.test:
        res = notify_mod.send_test()
    else:
        cfg = Tun2SocksConfig.load(args.config).sanitized()[0]
        res = notify_mod.run_pending(alerts_on=cfg.desktop_alerts != "off")
    res["message"] = describe_alert_result(res)
    _jprint(res) if args.json else print(res["message"])
    return 0


def cmd_daemon(args):
    """Run the background service. Started by systemd, as root."""
    if not is_root():
        print("The background service runs as root. systemd starts it.", file=sys.stderr)
        return 1
    from .daemon import run_forever

    return run_forever(args.config, args.weights)


def cmd_event(args):
    """Record a proxy event. Called by the proxy hook, which runs as root.

    Not elevated on purpose: only a system hook may write the state file.
    """
    if not _is_hook_context():
        return 1
    if not state_file.record_event(args.name, args.detail):
        print(f"Unknown event: {args.name}. Use one of: {', '.join(state_file.EVENTS)}", file=sys.stderr)
        return 2
    return 0


def cmd_report(args):
    """Print a support summary with private details hidden. For bug reports."""
    from .report import render

    print(render(), end="")
    return 0


def cmd_logs(args):
    cmd = ["journalctl", "-t", "smart-multipath", "-t", "tun2socks-automator", "--no-pager", "-n", str(args.lines)]
    if args.since:
        cmd += ["--since", args.since]
    return subprocess.call(cmd)


def build_parser():
    p = argparse.ArgumentParser(prog="smart-routing", description="Smart multi-WAN routing manager")
    p.add_argument("--version", action="version", version=__version__)
    p.add_argument("--config", default=DEFAULT_CONFIG_FILE)
    p.add_argument("--weights", default=DEFAULT_WEIGHTS_FILE)
    sub = p.add_subparsers(dest="cmd", required=True)
    # --config and --weights also work after the command name. Commands that
    # re-run themselves as root put them there.
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--config", default=argparse.SUPPRESS, help=argparse.SUPPRESS)
    common.add_argument("--weights", default=argparse.SUPPRESS, help=argparse.SUPPRESS)

    def add_cmd(name, **kw):
        return sub.add_parser(name, parents=[common], **kw)


    s = add_cmd("status", help="Show status and routing plan")
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_status)

    s = add_cmd("check", help="Audit dependencies and installed files")
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_check)

    s = add_cmd("apply", help="Compute and apply multipath routing")
    s.add_argument("--dry-run", action="store_true")
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_apply)

    s = add_cmd("verify", help="Run verification checks")
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_verify)

    s = add_cmd("setup", help="Install/configure system integration (idempotent)")
    s.add_argument("--install-deps", action="store_true")
    s.add_argument("--no-phone", action="store_true", help="Skip the proxy files")
    s.add_argument("--dry-run", action="store_true")
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_setup)

    s = add_cmd("weights", help="Get or set interface weights")
    s.add_argument("action", choices=["get", "set"])
    s.add_argument("iface", nargs="?")
    s.add_argument("value", nargs="?")
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_weights)

    s = add_cmd("service", help="Control tun2socks.service")
    s.add_argument("action", choices=["start", "stop", "restart", "status"])
    s.set_defaults(func=cmd_service)

    s = add_cmd("switch", help="Switch one connection on or off")
    s.add_argument("iface")
    s.add_argument("state", choices=["on", "off"])
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_switch)

    s = add_cmd("uninstall", help="Remove everything Setup installed (keeps your settings)")
    s.add_argument("--dry-run", action="store_true")
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_uninstall)

    s = add_cmd("on", help="Turn Smart Routing on (combine connections)")
    s.set_defaults(func=cmd_power)
    s = add_cmd("off", help="Turn Smart Routing off (back to normal internet)")
    s.set_defaults(func=cmd_power)

    s = add_cmd("shares", help="Set shares, for example: shares eno1=3 tun0=1")
    s.add_argument("pairs", nargs="*")
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_shares)

    s = add_cmd("proxy", help="Look for a running proxy")
    s.add_argument("action", choices=["detect"])
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_proxy)

    s = add_cmd("speedtest", help="Test connection speed (uses data)")
    s.add_argument("--iface", help="Test one connection only")
    s.add_argument("--combined", action="store_true", help="Also test all together")
    s.add_argument("--quick", action="store_true", help="1.5 seconds each, less data")
    s.add_argument("--seconds", type=float, default=speed_mod.FULL_SECONDS)
    s.add_argument("--url", default="")
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_speedtest)

    s = add_cmd("ipv6", help="Check or fix the IPv6 bypass on the proxy's Wi-Fi")
    s.add_argument("action", choices=["check", "fix"])
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_ipv6)

    s = add_cmd("phone-address", help="Record the proxy's address (used by the proxy hook)")
    s.add_argument("ip")
    s.set_defaults(func=cmd_phone_address)

    s = add_cmd("notify", help="Show a desktop alert for the newest proxy event (runs as you)")
    s.add_argument("--test", action="store_true", help="Send a test alert instead")
    s.add_argument("--json", action="store_true")
    s.set_defaults(func=cmd_notify)

    s = add_cmd("daemon", help="Run the background service (started by systemd)")
    s.set_defaults(func=cmd_daemon)

    s = add_cmd("event", help="Record a proxy event (used by the proxy hook)")
    s.add_argument("name", choices=state_file.EVENTS)
    s.add_argument("detail", nargs="?", default="")
    s.set_defaults(func=cmd_event)

    s = add_cmd("report", help="Print a support summary for a bug report (private details hidden)")
    s.set_defaults(func=cmd_report)

    s = add_cmd("logs", help="Show smart-multipath logs")
    s.add_argument("--since", default="")
    s.add_argument("-n", "--lines", type=int, default=80)
    s.set_defaults(func=cmd_logs)

    return p


def _ensure_path() -> None:
    """Hooks and services start with a short PATH. `ip` lives in /usr/sbin on some systems."""
    have = os.environ.get("PATH", "").split(":")
    extra = [d for d in ("/usr/local/sbin", "/usr/local/bin", "/usr/sbin", "/usr/bin", "/sbin", "/bin") if d not in have]
    os.environ["PATH"] = ":".join([p for p in have if p] + extra)


def main(argv=None):
    _ensure_path()
    setup_logging()
    parser = build_parser()
    args = parser.parse_args(argv)
    return int(args.func(args) or 0)


if __name__ == "__main__":
    raise SystemExit(main())
