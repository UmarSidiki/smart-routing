from __future__ import annotations

import ipaddress
import os
import re
import subprocess
from dataclasses import dataclass, field
from pathlib import Path

from .fsutil import atomic_write


def user_home() -> Path:
    """Home folder of the person using the app.

    Privileged commands run as root through pkexec or sudo, where Path.home()
    would be root's folder. Look the real user up instead.
    Override with SMART_ROUTING_HOME.
    """
    override = os.environ.get("SMART_ROUTING_HOME")
    if override:
        return Path(override)
    uid = os.environ.get("PKEXEC_UID") or os.environ.get("SUDO_UID")
    if uid and uid.isdigit():
        try:
            import pwd

            return Path(pwd.getpwuid(int(uid)).pw_dir)
        except KeyError:
            pass
    return Path.home()


def user_name() -> str:
    """Login name of the person using the app (the real user, even under pkexec)."""
    import pwd

    uid = os.environ.get("PKEXEC_UID") or os.environ.get("SUDO_UID")
    try:
        if uid and uid.isdigit():
            return pwd.getpwuid(int(uid)).pw_name
        return pwd.getpwuid(os.getuid()).pw_name
    except KeyError:
        return os.environ.get("USER", "")


DEFAULT_CONFIG_FILE = str(user_home() / ".config/tun2socks/config.env")
DEFAULT_WHITELIST_FILE = str(user_home() / ".config/tun2socks/whitelist.txt")
DEFAULT_WEIGHTS_FILE = "/etc/smart-multipath.weights"
DEFAULT_APP_CONFIG = "/etc/smart-routing/config.toml"

PROXY_MODES = ("auto", "manual", "off")
# When this file exists, Smart Routing is turned off: it removes its own route
# and leaves the computer on normal internet. Root-owned, so only the
# password-protected `smart-routing off` can create it.
DISABLED_FLAG = "/etc/smart-routing/disabled"


def is_enabled(flag: str = DISABLED_FLAG) -> bool:
    return not Path(flag).exists()
DEFAULT_SPEEDTEST_URL = "https://speed.cloudflare.com/__down?bytes=50000000"

def is_ipv4(value: str) -> bool:
    try:
        return isinstance(ipaddress.ip_address(value), ipaddress.IPv4Address)
    except ValueError:
        return False


ENV_KEY_RE = re.compile(r"^[A-Z][A-Z0-9_]*$")
IFACE_RE = re.compile(r"^[a-zA-Z0-9_.:-]+$")


@dataclass
class Tun2SocksConfig:
    proxy_ip: str = ""
    proxy_port: str = "1080"
    proxy_type: str = "socks5"
    tun_interface: str = "tun0"
    proxy_mode: str = "auto"  # auto, manual or off
    # auto, or the adapter that reaches the phone (a Wi-Fi name such as wlp3s0).
    proxy_wifi: str = "auto"
    speedtest_url: str = DEFAULT_SPEEDTEST_URL
    desktop_alerts: str = "on"  # on or off: show a banner for phone events
    health_check: str = "on"  # on or off: pause a connection that has no internet
    health_targets: str = "1.1.1.1:443,8.8.8.8:443"
    extra: dict[str, str] = field(default_factory=dict)

    @classmethod
    def load(cls, path: str | Path = DEFAULT_CONFIG_FILE) -> "Tun2SocksConfig":
        p = Path(path)
        cfg = cls()
        if not p.exists():
            return cfg
        for raw in p.read_text(errors="ignore").splitlines():
            line = raw.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            k, v = line.split("=", 1)
            k = k.strip()
            v = v.strip()
            if v.startswith('"') and v.endswith('"') and len(v) >= 2:
                v = v[1:-1]
            elif v.startswith("'") and v.endswith("'") and len(v) >= 2:
                v = v[1:-1]
            if k == "PROXY_IP":
                cfg.proxy_ip = v
            elif k == "PROXY_PORT":
                cfg.proxy_port = v
            elif k == "PROXY_TYPE":
                cfg.proxy_type = v
            elif k == "TUN_INTERFACE":
                cfg.tun_interface = v or "tun0"
            elif k == "PROXY_MODE":
                cfg.proxy_mode = v or "auto"
            elif k == "PROXY_WIFI":
                cfg.proxy_wifi = v or "auto"
            elif k == "SPEEDTEST_URL":
                cfg.speedtest_url = v or DEFAULT_SPEEDTEST_URL
            elif k == "DESKTOP_ALERTS":
                cfg.desktop_alerts = v or "on"
            elif k == "HEALTH_CHECK":
                cfg.health_check = v or "on"
            elif k == "HEALTH_TARGETS":
                cfg.health_targets = v or "1.1.1.1:443,8.8.8.8:443"
            elif ENV_KEY_RE.match(k):
                cfg.extra[k] = v
        return cfg

    def validate(self) -> list[str]:
        errors = []
        if self.proxy_ip:
            try:
                ipaddress.ip_address(self.proxy_ip)
            except Exception:
                errors.append(f"Invalid PROXY_IP: {self.proxy_ip!r}")
        if self.proxy_port:
            if not self.proxy_port.isdigit() or not (1 <= int(self.proxy_port) <= 65535):
                errors.append(f"Invalid PROXY_PORT: {self.proxy_port!r}")
        if self.proxy_type and self.proxy_type not in {"socks5", "socks4", "http", "https"}:
            errors.append(f"Invalid PROXY_TYPE: {self.proxy_type!r}")
        if not IFACE_RE.match(self.tun_interface or ""):
            errors.append(f"Invalid TUN_INTERFACE: {self.tun_interface!r}")
        if self.proxy_mode not in PROXY_MODES:
            errors.append(f"Invalid PROXY_MODE: {self.proxy_mode!r} (use auto, manual or off)")
        wifi = self.proxy_wifi or "auto"
        if wifi != "auto" and not IFACE_RE.match(wifi):
            errors.append(f"Invalid PROXY_WIFI: {self.proxy_wifi!r} (use auto or a connection name)")
        if self.desktop_alerts not in ("on", "off"):
            errors.append(f"Invalid DESKTOP_ALERTS: {self.desktop_alerts!r} (use on or off)")
        if self.health_check not in ("on", "off"):
            errors.append(f"Invalid HEALTH_CHECK: {self.health_check!r} (use on or off)")
        if self.health_targets:
            from .health import parse_targets

            wanted = [p for p in self.health_targets.split(",") if p.strip()]
            if len(parse_targets(self.health_targets)) != len(wanted):
                errors.append(f"Invalid HEALTH_TARGETS: {self.health_targets!r} (use address:port, for example 1.1.1.1:443)")
        url = self.speedtest_url
        if not url.startswith(("http://", "https://")) or any(c in url for c in '"$`\\ \n'):
            errors.append(f"Invalid SPEEDTEST_URL: {url!r}")
        return errors

    def sanitized(self) -> tuple["Tun2SocksConfig", list[str]]:
        """A copy that is safe to use as root, and what had to be dropped.

        This file lives in the user's home folder, so anything running as the
        user can edit it. Bad values fall back to the defaults instead of
        reaching a command.
        """
        safe = Tun2SocksConfig(
            proxy_ip=self.proxy_ip, proxy_port=self.proxy_port, proxy_type=self.proxy_type,
            tun_interface=self.tun_interface, proxy_mode=self.proxy_mode, proxy_wifi=self.proxy_wifi,
            speedtest_url=self.speedtest_url, desktop_alerts=self.desktop_alerts, health_check=self.health_check,
            health_targets=self.health_targets, extra=dict(self.extra),
        )
        dropped = []
        if safe.proxy_ip and not is_ipv4(safe.proxy_ip):
            dropped.append("PROXY_IP")
            safe.proxy_ip = ""
        if not IFACE_RE.match(safe.tun_interface or "") or safe.tun_interface.startswith("-"):
            dropped.append("TUN_INTERFACE")
            safe.tun_interface = "tun0"
        if safe.proxy_mode not in PROXY_MODES:
            dropped.append("PROXY_MODE")
            safe.proxy_mode = "auto"
        wifi = safe.proxy_wifi or "auto"
        if wifi != "auto" and (not IFACE_RE.match(wifi) or wifi.startswith("-")):
            dropped.append("PROXY_WIFI")
            safe.proxy_wifi = "auto"
        if safe.desktop_alerts not in ("on", "off"):
            dropped.append("DESKTOP_ALERTS")
            safe.desktop_alerts = "on"
        if safe.health_check not in ("on", "off"):
            dropped.append("HEALTH_CHECK")
            safe.health_check = "on"
        from .health import parse_targets

        wanted = [p for p in safe.health_targets.split(",") if p.strip()]
        if len(parse_targets(safe.health_targets)) != len(wanted):
            dropped.append("HEALTH_TARGETS")
            safe.health_targets = "1.1.1.1:443,8.8.8.8:443"
        return safe, dropped

    def to_env(self) -> str:
        # Preserve known keys first in stable order; keep extras.
        data = {
            "PROXY_IP": self.proxy_ip,
            "PROXY_PORT": self.proxy_port,
            "PROXY_TYPE": self.proxy_type,
            "TUN_INTERFACE": self.tun_interface,
            "PROXY_MODE": self.proxy_mode,
            "PROXY_WIFI": self.proxy_wifi or "auto",
            "SPEEDTEST_URL": self.speedtest_url,
            "DESKTOP_ALERTS": self.desktop_alerts,
            "HEALTH_CHECK": self.health_check,
            "HEALTH_TARGETS": self.health_targets,
        }
        for k, v in self.extra.items():
            if k not in data:
                data[k] = v
        lines = []
        for k, v in data.items():
            if not ENV_KEY_RE.match(k):
                continue
            vv = str(v).replace('"', '')
            lines.append(f'{k}="{vv}"')
        return "\n".join(lines) + "\n"

    def save(self, path: str | Path = DEFAULT_CONFIG_FILE) -> None:
        p = Path(path)
        p.parent.mkdir(parents=True, exist_ok=True)
        atomic_write(p, self.to_env())


def load_weights(path: str | Path = DEFAULT_WEIGHTS_FILE) -> dict[str, int]:
    p = Path(path)
    weights: dict[str, int] = {}
    if not p.exists():
        return weights
    for raw in p.read_text(errors="ignore").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split()
        if len(parts) < 2:
            continue
        iface, w = parts[0], parts[1]
        if not IFACE_RE.match(iface):
            continue
        if w.isdigit() and int(w) >= 0:  # 0 means switched off
            weights[iface] = int(w)
    return weights


def save_weights(weights: dict[str, int], path: str | Path = DEFAULT_WEIGHTS_FILE) -> None:
    p = Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    lines = ["# iface weight", "# higher weight = more new connections, 0 = switched off"]
    for iface in sorted(weights):
        if IFACE_RE.match(iface) and int(weights[iface]) >= 0:
            lines.append(f"{iface} {int(weights[iface])}")
    atomic_write(p, "\n".join(lines) + "\n")


def load_whitelist(path: str | Path = DEFAULT_WHITELIST_FILE) -> list[str]:
    p = Path(path)
    if not p.exists():
        return []
    out = []
    for raw in p.read_text(errors="ignore").splitlines():
        s = raw.strip()
        if s and not s.startswith("#"):
            out.append(s)
    return out


def save_whitelist(entries: list[str], path: str | Path = DEFAULT_WHITELIST_FILE) -> None:
    p = Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    clean = []
    for e in entries:
        s = str(e).strip()
        if s and not s.startswith("#"):
            clean.append(s)
    atomic_write(p, "\n".join(clean) + ("\n" if clean else ""))


PROXY_ARG_RE = re.compile(r"-proxy\s+(\w+)://([^:/\s]+):(\d+)")
DEVICE_ARG_RE = re.compile(r"-device\s+(\S+)")


def parse_tun2socks_cmdline(line: str) -> dict | None:
    """Read the proxy a running tun2socks was started with."""
    m = PROXY_ARG_RE.search(line)
    if not m:
        return None
    dev = DEVICE_ARG_RE.search(line)
    return {
        "type": m.group(1),
        "ip": m.group(2),
        "port": m.group(3),
        "tun_interface": dev.group(1) if dev else "tun0",
    }


def detect_proxy() -> dict | None:
    """Find the proxy from the running tun2socks program, if there is one."""
    try:
        p = subprocess.run(["pgrep", "-a", "-x", "tun2socks"], capture_output=True, text=True, timeout=4)
    except Exception:
        return None
    for line in p.stdout.splitlines():
        found = parse_tun2socks_cmdline(line)
        # Any program can be named tun2socks. Trust only a plain address and name.
        if found and is_ipv4(found["ip"]) and IFACE_RE.match(found["tun_interface"]) \
                and not found["tun_interface"].startswith("-"):
            return found
    return None
