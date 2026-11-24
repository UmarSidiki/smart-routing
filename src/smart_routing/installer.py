from __future__ import annotations

import shutil
import subprocess
from dataclasses import dataclass, asdict
from pathlib import Path

from .config import DEFAULT_CONFIG_FILE, DEFAULT_WHITELIST_FILE, Tun2SocksConfig, save_weights
from .diagnostics import check_dependencies
from .privileges import is_root
from .systemd_nm import ASSETS, install_asset, patch_99_tun2socks


ARCH_DEPS = ["python", "python-pyqt6", "polkit", "iproute2", "systemd", "networkmanager", "jq"]
ARCH_OPTIONAL = ["tun2socks"]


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
    info = {"id": "", "like": "", "name": "", "pkg": None}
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
    if shutil.which("pacman"):
        info["pkg"] = "pacman"
    elif shutil.which("apt-get"):
        info["pkg"] = "apt"
    elif shutil.which("dnf"):
        info["pkg"] = "dnf"
    return info


def install_dependencies(dry_run: bool = False) -> list[StepResult]:
    osinfo = detect_os()
    results = []
    if osinfo.get("pkg") != "pacman":
        results.append(StepResult("deps", "manual", f"Unsupported/unknown package manager ({osinfo.get('pkg')}); install: {', '.join(ARCH_DEPS)} and tun2socks"))
        return results
    missing = []
    for pkg in ARCH_DEPS:
        p = _run(["pacman", "-Q", pkg])
        if p.returncode != 0:
            missing.append(pkg)
    if shutil.which("tun2socks") is None:
        # tun2socks may be in AUR; don't hard-fail automated pacman -S
        results.append(StepResult("tun2socks", "skipped", "tun2socks is not installed. You only need it to use a phone as a proxy."))
    if not missing:
        results.append(StepResult("deps", "unchanged", "All pacman dependencies present"))
        return results
    if dry_run:
        results.append(StepResult("deps", "would-install", "pacman -S --needed " + " ".join(missing)))
        return results
    cmd = ["pacman", "-S", "--needed", "--noconfirm"] + missing
    p = _run(cmd)
    if p.returncode == 0:
        results.append(StepResult("deps", "installed", " ".join(cmd)))
    else:
        results.append(StepResult("deps", "failed", p.stderr.strip() or p.stdout.strip()))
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


def install_assets(dry_run: bool = False, phone: bool = True) -> list[StepResult]:
    results = []
    for name in ["smart_multipath", "dispatcher_90", "sysctl"]:
        r = install_asset(name, dry_run=dry_run)
        results.append(StepResult(name, r["status"], r.get("path", ""), r.get("backup")))
    if phone:
        r = install_asset("tun2socks_service", dry_run=dry_run)
        results.append(StepResult("tun2socks_service", r["status"], r.get("path", ""), r.get("backup")))
        r = patch_99_tun2socks(dry_run=dry_run)
        results.append(StepResult(r["name"], r["status"], r.get("path", ""), r.get("backup")))
    else:
        for name in ("tun2socks_service", "dispatcher_99"):
            results.append(StepResult(name, "skipped", "Not needed: no phone proxy"))
    # CLI launcher
    launcher = Path("/usr/local/bin/smart-routing")
    from .privileges import package_root

    content = (
        "#!/usr/bin/env bash\n"
        f'export PYTHONPATH="{package_root()}${{PYTHONPATH:+:$PYTHONPATH}}"\n'
        'exec /usr/bin/python3 -m smart_routing.cli "$@"\n'
    )
    if launcher.exists() and launcher.read_text(errors="ignore") == content:
        results.append(StepResult("cli_launcher", "unchanged", str(launcher)))
    elif dry_run:
        results.append(StepResult("cli_launcher", "would-install", str(launcher)))
    else:
        launcher.parent.mkdir(parents=True, exist_ok=True)
        backup = None
        if launcher.exists():
            from .systemd_nm import backup_file
            backup = backup_file(launcher)
        tmp = launcher.with_suffix(".tmp")
        tmp.write_text(content)
        tmp.chmod(0o755)
        tmp.replace(launcher)
        results.append(StepResult("cli_launcher", "installed", str(launcher), backup))
    return results


def apply_system(dry_run: bool = False) -> list[StepResult]:
    results = []
    cmds = [["systemctl", "daemon-reload"], ["sysctl", "--system"]]
    for cmd in cmds:
        if dry_run:
            results.append(StepResult(cmd[0], "would-run", " ".join(cmd)))
            continue
        p = _run(cmd)
        results.append(StepResult(cmd[0], "ok" if p.returncode == 0 else "failed", (p.stdout or p.stderr).strip()[-400:]))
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
    """Remove only the lines Smart Routing added to your own phone hook."""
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
                tmp = PHONE_HOOK.with_suffix(".tmp")
                tmp.write_text(cleaned)
                tmp.chmod(PHONE_HOOK.stat().st_mode & 0o777)
                tmp.replace(PHONE_HOOK)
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

    # 5. Tell systemd.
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
