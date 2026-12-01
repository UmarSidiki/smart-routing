from __future__ import annotations

import shutil
import subprocess
from dataclasses import dataclass, asdict
from pathlib import Path

from .config import DEFAULT_CONFIG_FILE, DEFAULT_WHITELIST_FILE, Tun2SocksConfig, save_weights
from . import program_files
from .diagnostics import check_dependencies
from .privileges import is_root
from .fsutil import atomic_write
from .systemd_nm import ASSETS, install_asset, install_bytes, patch_99_tun2socks


SERVICE_NAME = "smart-routing.service"
OPTIONAL_STEPS = ("service_enable", "service_restart")
# Where these live is defined once, in systemd_nm.ASSETS.
DAEMON_UNIT = ASSETS["daemon_unit"]["dst"]
NOTIFY_PATH_UNIT = "smart-routing-notify.path"
NOTIFY_FILES = [ASSETS["notify_path"]["dst"], ASSETS["notify_service"]["dst"]]

# What Smart Routing needs, per distribution family, and the package manager that installs it.
# The same app runs on any of them: the names are the ones that distro's package manager knows.
# tun2socks is optional everywhere: the proxy is only needed for a phone proxy, never for plain sharing.
FAMILY_PACKAGES: dict[str, dict] = {
    "arch": {
        "manager": "pacman",
        "deps": ["python", "python-pyqt6", "python-setuptools", "polkit", "iproute2", "systemd", "networkmanager", "jq"],
        "optional": ["tun2socks"],
    },
    "debian": {
        "manager": "apt",
        "deps": ["python3", "python3-pyqt6", "python3-setuptools", "polkit", "iproute2", "network-manager", "jq"],
        "optional": ["tun2socks"],
    },
    "fedora": {
        "manager": "dnf",
        "deps": ["python3", "python3-qt6", "python3-setuptools", "polkit", "iproute", "NetworkManager", "jq"],
        "optional": ["tun2socks"],
    },
    "opensuse": {
        "manager": "zypper",
        "deps": ["python3", "python3-pyqt6", "python3-setuptools", "polkit", "iproute2", "networkmanager", "jq"],
        "optional": ["tun2socks"],
    },
    "alpine": {
        "manager": "apk",
        "deps": ["python3", "py3-qt6", "py3-pip"],
        "optional": ["tun2socks"],
    },
}

GENERIC_DEPS = ["python3", "python3-pyqt6", "python-setuptools", "polkit", "iproute2", "network-manager", "jq"]


@dataclass
class StepResult:
    name: str
    status: str
    detail: str = ""
    backup: str | None = None

    def to_dict(self):
        return asdict(self)


def _run(cmd: list[str], check: bool = False) -> subprocess.CompletedProcess:
    p = subprocess.run(cmd, capture_output=True, text=True)
    if check and p.returncode != 0:
        raise RuntimeError(p.stderr.strip() or p.stdout.strip() or "command failed")
    return p


def detect_os() -> dict:
    info = {"id": "", "like": "", "name": "", "pkg": None, "family": "other"}
    p = Path("/etc/os-release")
    if p.exists():
        for line in p.read_text(errors="ignore").splitlines():
            if "=" not in line:
                continue
            k, v = line.split("=", 1)
            v = v.strip().strip('"')
            info[k.lower()] = v
    info["id"] = info.get("id", "")
    info["like"] = info.get("id_like", info.get("like", ""))
    info["name"] = info.get("pretty_name", info.get("name", ""))
    hay = f"{info.get('id', '')} {info.get('like', '')}".casefold()
    if any(tag in hay for tag in ("debian", "ubuntu", "mint", "pop", "raspbian", "kali")):
        family = "debian"
    elif any(tag in hay for tag in ("fedora", "rhel", "redhat", "rocky", "almalinux", "centos")):
        family = "fedora"
    elif any(tag in hay for tag in ("suse", "opensuse")):
        family = "opensuse"
    elif any(tag in hay for tag in ("arch", "manjaro", "endeavouros", "endeavour", "arcolinux", "garuda")):
        family = "arch"
    elif "alpine" in hay:
        family = "alpine"
    else:
        family = "other"
    info["family"] = family
    spec = FAMILY_PACKAGES.get(family)
    info["pkg"] = spec["manager"] if spec else None
    return info


def _package_present(manager: str, pkg: str) -> bool:
    """Is this package known to the distribution's package manager? False when it is missing."""
    if manager == "pacman":
        return _run(["pacman", "-Q", pkg]).returncode == 0
    if manager == "apt":
        return _run(["apt-cache", "show", pkg]).returncode == 0
    if manager == "dnf":
        return _run(["dnf", "list", "available", pkg]).returncode == 0
    if manager == "zypper":
        return _run(["zypper", "info", pkg]).returncode == 0
    if manager == "apk":
        return _run(["apk", "info", pkg]).returncode == 0
    return True  # an unknown manager: assume the package is there, never try to install


def _missing_packages(manager: str, pkgs: list[str]) -> list[str]:
    return [pkg for pkg in pkgs if not _package_present(manager, pkg)]


def _install_command(manager: str, pkgs: list[str]) -> list[str]:
    if manager == "pacman":
        return ["pacman", "-S", "--needed", "--noconfirm", *pkgs]
    if manager == "apt":
        return ["apt-get", "install", "-y", "--no-install-recommends", *pkgs]
    if manager == "dnf":
        return ["dnf", "install", "-y", *pkgs]
    if manager == "zypper":
        return ["zypper", "install", "-y", *pkgs]
    if manager == "apk":
        return ["apk", "add", *pkgs]
    return list(pkgs)


def install_dependencies(dry_run: bool = False) -> list[StepResult]:
    osinfo = detect_os()
    results = []
    family = osinfo.get("family") or "other"
    spec = FAMILY_PACKAGES.get(family)
    manager = spec["manager"] if spec else None
    if not manager:
        results.append(StepResult(
            "deps", "manual",
            f"Unsupported/unknown package manager ({osinfo.get('pkg')}); install: {', '.join(GENERIC_DEPS)} and tun2socks",
        ))
        return results
    missing = _missing_packages(manager, list(spec["deps"]))
    if not missing:
        results.append(StepResult("deps", "unchanged", f"All packages present ({manager})"))
        if shutil.which("tun2socks") is None:
            # tun2socks may be in an AUR or a distro package; do not hard-fail an automated install.
            results.append(StepResult("tun2socks", "skipped", "tun2socks is not installed. You only need it to use a proxy."))
        return results
    cmd = _install_command(manager, missing)
    if dry_run:
        results.append(StepResult("deps", "would-install", " ".join(cmd)))
        return results
    p = _run(cmd)
    if p.returncode == 0:
        results.append(StepResult("deps", "installed", " ".join(cmd)))
    else:
        results.append(StepResult("deps", "failed", p.stderr.strip() or p.stdout.strip()))
    if shutil.which("tun2socks") is None:
        results.append(StepResult("tun2socks", "skipped", "tun2socks is not installed. You only need it to use a proxy."))
    return results


def ensure_config_files(dry_run: bool = False) -> list[StepResult]:
    results = []
    cfg_path = Path(DEFAULT_CONFIG_FILE)
    wl_path = Path(DEFAULT_WHITELIST_FILE)
    if cfg_path.exists():
        results.append(StepResult("config.env", "unchanged", str(cfg_path)))
    else:
        if dry_run:
            results.append(StepResult("config.env", "would-create", str(cfg_path)))
        else:
            cfg_path.parent.mkdir(parents=True, exist_ok=True)
            Tun2SocksConfig().save(cfg_path)
            results.append(StepResult("config.env", "created", str(cfg_path)))
    if wl_path.exists():
        results.append(StepResult("whitelist.txt", "unchanged", str(wl_path)))
    else:
        if dry_run:
            results.append(StepResult("whitelist.txt", "would-create", str(wl_path)))
        else:
            wl_path.parent.mkdir(parents=True, exist_ok=True)
            wl_path.write_text("")
            results.append(StepResult("whitelist.txt", "created", str(wl_path)))
    weights = Path("/etc/smart-multipath.weights")
    if weights.exists():
        results.append(StepResult("weights", "unchanged", str(weights)))
    else:
        if dry_run:
            results.append(StepResult("weights", "would-create", str(weights)))
        else:
            save_weights({}, weights)  # empty: every connection gets an equal share
            results.append(StepResult("weights", "created", str(weights)))
    return results


def launcher_text() -> str:
    """The `smart-routing` command. It must not trust the caller's Python settings,
    because root may run it (hooks, sudo)."""
    return (
        "#!/bin/sh\n"
        f"exec /usr/bin/python3 -I -c 'import sys; sys.path.insert(0, \"{program_files.lib_for_root()}\"); "
        "from smart_routing.cli import main; raise SystemExit(main(sys.argv[1:]))' \"$@\"\n"
    )


def install_assets(dry_run: bool = False, phone: bool = True) -> list[StepResult]:
    results = []
    # First: the root-owned copy of the code and the helper. Everything that
    # runs as root later uses them, not the folder the app was started from.
    for r in program_files.install(dry_run=dry_run):
        results.append(StepResult(r["name"], r["status"], r.get("detail") or r.get("path", ""), r.get("backup")))
    for name in ["smart_multipath", "dispatcher_90", "sysctl", "daemon_unit", "notify_path", "notify_service"]:
        r = install_asset(name, dry_run=dry_run)
        results.append(StepResult(name, r["status"], r.get("path", ""), r.get("backup")))
    if phone:
        r = install_asset("tun2socks_service", dry_run=dry_run)
        results.append(StepResult("tun2socks_service", r["status"], r.get("path", ""), r.get("backup")))
        r = patch_99_tun2socks(dry_run=dry_run)
        results.append(StepResult(r["name"], r["status"], r.get("path", ""), r.get("backup")))
    else:
        for name in ("tun2socks_service", "dispatcher_99"):
            results.append(StepResult(name, "skipped", "Not needed: no proxy"))
    # CLI launcher. Runs the root-owned copy, ignores the caller's Python settings.
    r = install_bytes(Path("/usr/local/bin/smart-routing"), launcher_text().encode(), 0o755, "cli_launcher", dry_run)
    results.append(StepResult(r["name"], r["status"], r["path"], r.get("backup")))
    return results


def _user_systemctl(verb: str) -> subprocess.CompletedProcess | None:
    """Run `systemctl --user <verb>` on the alert watcher in the owner's own session.

    None when there is no ordinary owner to do it for (running as root with no user).
    """
    from .config import user_name

    owner = user_name()
    if not owner or owner == "root":
        return None
    return _run(["systemctl", "--machine", f"{owner}@.host", "--user", verb, NOTIFY_PATH_UNIT])


def _enable_alerts(dry_run: bool) -> list[StepResult]:
    """Turn on the alert watcher for every user, and start it for the owner now.

    Starting it now is best effort: the owner's session may not be reachable
    (no graphical login yet). Then it starts at their next login.
    """
    if dry_run:
        return [StepResult("alerts", "would-run", f"systemctl --global enable {NOTIFY_PATH_UNIT}")]
    p = _run(["systemctl", "--global", "enable", NOTIFY_PATH_UNIT])
    if p.returncode != 0:
        return [StepResult("alerts", "failed", (p.stderr or p.stdout).strip()[-300:])]
    start = _user_systemctl("start")
    if start is not None and start.returncode != 0:
        return [StepResult("alerts", "later", "Alerts start the next time you log in.")]
    return [StepResult("alerts", "ok", "")]


def apply_system(dry_run: bool = False) -> list[StepResult]:
    results = []
    # restart (not just start) so a service that is already running picks up new code.
    cmds = [
        ("systemctl", ["systemctl", "daemon-reload"]),
        ("sysctl", ["sysctl", "--system"]),
        ("service_enable", ["systemctl", "enable", SERVICE_NAME]),
        ("service_restart", ["systemctl", "restart", SERVICE_NAME]),
    ]
    for name, cmd in cmds:
        if dry_run:
            results.append(StepResult(name, "would-run", " ".join(cmd)))
            continue
        p = _run(cmd)
        # The background service is optional: routing works without it. If it cannot
        # start, ask for a look instead of failing the whole Setup.
        bad = "manual" if name in OPTIONAL_STEPS else "failed"
        results.append(StepResult(name, "ok" if p.returncode == 0 else bad, (p.stdout or p.stderr).strip()[-400:]))
    results.extend(_enable_alerts(dry_run))
    # run smart-multipath once
    sm = Path("/usr/local/bin/smart-multipath.sh")
    if sm.exists():
        if dry_run:
            results.append(StepResult("smart-multipath", "would-run", str(sm)))
        else:
            p = _run([str(sm)])
            results.append(StepResult("smart-multipath", "ok" if p.returncode == 0 else "failed", (p.stdout or p.stderr).strip()[-400:]))
    return results


def run_setup(install_deps: bool = False, dry_run: bool = False, phone: bool = True) -> dict:
    if not is_root() and not dry_run:
        return {"ok": False, "error": "setup requires root; run via pkexec or sudo"}
    results: list[StepResult] = []
    results.append(StepResult("os", "ok", str(detect_os())))
    if install_deps:
        results.extend(install_dependencies(dry_run=dry_run))
    results.extend(ensure_config_files(dry_run=dry_run))
    results.extend(install_assets(dry_run=dry_run, phone=phone))
    results.extend(apply_system(dry_run=dry_run))
    dep_checks = check_dependencies()
    return {
        "ok": all(r.status not in {"failed"} for r in results),
        "dry_run": dry_run,
        "results": [r.to_dict() for r in results],
        "dependencies": dep_checks,
    }


# ---------------------------------------------------------------- remove everything

OWNED_FILES = [
    Path("/usr/local/bin/smart-multipath.sh"),
    Path("/usr/local/bin/smart-routing"),
    Path("/etc/NetworkManager/dispatcher.d/90-smart-multipath"),
    Path("/etc/sysctl.d/99-multipath.conf"),
    Path("/etc/smart-multipath.weights"),
    program_files.HELPER_PATH,
    program_files.POLICY_PATH,
    DAEMON_UNIT,
    *NOTIFY_FILES,
]
OWNED_DIRS = [Path("/etc/smart-routing")]
SERVICE = Path("/etc/systemd/system/tun2socks.service")
PHONE_HOOK = Path("/etc/NetworkManager/dispatcher.d/99-tun2socks")
HOOK_LINES = (
    "/usr/local/bin/smart-multipath.sh || true",
    "# Recompute multipath routes after proxy comes up",
)


def find_backups(path: Path) -> list[Path]:
    """Backups Setup made of `path`, oldest first. Knows both naming styles."""
    found = list(path.parent.glob(path.name + ".bak.smart-routing.*"))
    found += list(path.parent.glob(path.name + ".bak.smart-multipath"))
    return sorted(found, key=lambda p: p.stat().st_mtime)


def unpatch_hook_text(text: str) -> str:
    """Remove only the lines Smart Routing added to your own proxy hook."""
    out = []
    for line in text.splitlines(keepends=True):
        if line.strip() in HOOK_LINES:
            continue
        out.append(line)
    cleaned = "".join(out)
    # Setup added a blank line before its comment; drop the doubled blank line it leaves.
    while "\n\n\n" in cleaned:
        cleaned = cleaned.replace("\n\n\n", "\n\n")
    return cleaned


def uninstall(dry_run: bool = False, proxy_ip: str | None = None) -> dict:
    """Undo Setup. Your settings in your home folder are kept."""
    from .systemd_nm import RESOURCE_DIR, render_asset

    if not is_root() and not dry_run:
        return {"ok": False, "error": "Removing needs root; run through pkexec or sudo"}
    results: list[StepResult] = []

    # 0. Stop the background service first. Left running, it would put the
    #    routes back as soon as they are removed.
    if DAEMON_UNIT.exists():
        if dry_run:
            results.append(StepResult("background_service", "would-stop", SERVICE_NAME))
        else:
            p = _run(["systemctl", "disable", "--now", SERVICE_NAME])
            results.append(StepResult("background_service", "stopped" if p.returncode == 0 else "failed",
                                      (p.stderr or "").strip()[-300:] or SERVICE_NAME))

    if any(f.exists() for f in NOTIFY_FILES):
        if dry_run:
            results.append(StepResult("alerts", "would-stop", NOTIFY_PATH_UNIT))
        else:
            _run(["systemctl", "--global", "disable", NOTIFY_PATH_UNIT])
            _user_systemctl("stop")
            results.append(StepResult("alerts", "stopped", NOTIFY_PATH_UNIT))

    # 1. Routes first, so normal internet carries on.
    if dry_run:
        results.append(StepResult("routes", "would-remove", "Smart Routing's routes"))
    else:
        from .routing import clear_all

        clear_all(proxy_ip)
        results.append(StepResult("routes", "removed", "Smart Routing's routes"))

    def attempt(name: str, done_status: str, detail: str, action) -> None:
        """Run one step. A failure is reported and the next step still runs."""
        if dry_run:
            results.append(StepResult(name, "would-" + {"removed": "remove", "restored": "restore",
                                                        "unpatched": "unpatch"}[done_status], detail))
            return
        try:
            action()
            results.append(StepResult(name, done_status, detail))
        except OSError as e:
            results.append(StepResult(name, "failed", f"{detail}: {e.strerror or e}"))

    # 2. Files Smart Routing owns.
    for f in OWNED_FILES:
        if f.exists():
            attempt(f.name, "removed", str(f), f.unlink)
    for d in OWNED_DIRS:
        if d.exists():
            attempt("switch_dir", "removed", str(d), lambda d=d: shutil.rmtree(d))

    # 3. Your phone hook: remove only the lines Smart Routing added. Never delete
    #    the file: it is your own proxy auto-detect script, even when it matches
    #    the copy bundled with Smart Routing.
    if PHONE_HOOK.exists():
        text = PHONE_HOOK.read_text(errors="ignore")
        cleaned = unpatch_hook_text(text)
        if cleaned != text:
            def write_hook():
                atomic_write(PHONE_HOOK, cleaned, PHONE_HOOK.stat().st_mode & 0o777)
            attempt("dispatcher_99", "unpatched", str(PHONE_HOOK), write_hook)

    # 4. Phone tunnel service: put your original back if Setup replaced it.
    if SERVICE.exists():
        ours = render_asset(RESOURCE_DIR / "tun2socks.service")
        if SERVICE.read_bytes() == ours:
            backups = find_backups(SERVICE)
            if backups:
                attempt("tun2socks_service", "restored", f"{SERVICE} from {backups[0].name}",
                        lambda: shutil.copy2(backups[0], SERVICE))
            else:
                attempt("tun2socks_service", "removed", str(SERVICE), SERVICE.unlink)

    # 5. The root-owned copy of the code goes last. This command may be running
    #    from it, and everything it needs is already loaded.
    for d in (program_files.INSTALL_ROOT, program_files.HELPER_PATH.parent):
        if d.exists():
            attempt("program_files", "removed", str(d), lambda d=d: shutil.rmtree(d))

    # 6. Tell systemd.
    if dry_run:
        results.append(StepResult("systemctl", "would-run", "systemctl daemon-reload"))
    else:
        p = _run(["systemctl", "daemon-reload"])
        results.append(StepResult("systemctl", "ok" if p.returncode == 0 else "failed", (p.stderr or "").strip()[-300:]))

    return {
        "ok": all(r.status != "failed" for r in results),
        "dry_run": dry_run,
        "removed": True,
        "results": [r.to_dict() for r in results],
        "note": "Network settings changed for sharing return to normal after a restart. Your settings in your home folder were kept.",
    }
