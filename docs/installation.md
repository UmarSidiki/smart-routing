# Installation

## Target platform

- Arch Linux / CachyOS (primary)
- systemd
- NetworkManager
- Python 3.10+
- PyQt6 (for GUI)
- tun2socks

## Dependencies

Arch packages:

```bash
sudo pacman -S --needed python python-pyqt6 polkit iproute2 systemd networkmanager jq
```

`tun2socks` must also be installed and available as `/usr/bin/tun2socks` (or in PATH). If it is not in your enabled repos, install from AUR/manual package and rerun setup.

## Install app

```bash
cd "Smart Routing"
./scripts/install.sh
```

The installer script will:
- install Python/PyQt6/polkit deps on Arch (if missing)
- install Smart Routing as an editable package for the current user
- install desktop launcher entry

## Configure system (idempotent)

```bash
smart-routing check
sudo smart-routing setup --install-deps
smart-routing verify
```

`setup` is safe to rerun. It backs up managed files before overwriting and preserves:
- `~/.config/tun2socks/config.env`
- `~/.config/tun2socks/whitelist.txt`

## GUI

```bash
smart-routing-gui
```

Privileged actions prompt through `pkexec`.

## Uninstall

```bash
cd "Smart Routing"
./scripts/uninstall.sh
```

Use `--keep-config` behavior by manually preserving config files; uninstall script keeps user config.env/whitelist by default.
