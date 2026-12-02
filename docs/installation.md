# Installation

## Requirements

| | Linux | macOS | Windows |
|---|---|---|---|
| Rust 1.83+ (to build) | yes, from [rustup.rs](https://rustup.rs) | yes | yes |
| `ip` (iproute2) | yes, the only runtime dependency | no | no |
| systemd | for the background service | no | no |
| root | `sr install`, `sr daemon`, `sr apply`, `sr cleanup` only | no | no |
| `/dev/net/tun` | VPN mode | no | no |

On Linux the installer names the right package command if `ip` is missing: `sudo apt install iproute2`, `sudo dnf install iproute`, `sudo zypper install iproute2`, `doas apk add iproute2` or `sudo pacman -S iproute2`.

## Linux

```bash
git clone https://github.com/UmarSidiki/smart-routing.git
cd smart-routing
./scripts/install.sh              # builds in release mode; on Linux runs `sudo sr install`
```

The script also closes an open Smart Routing window and reopens it with the new version, removes
older copies from `~/.local/bin` and the menu entries they wrote, and checks that the service
started. If Smart Routing is already installed from a `.deb`, `.rpm` or Arch package it stops and
says how to remove the package, since two copies would each have a service (`--force` installs
anyway).

`sr install` places these files, then runs `systemctl daemon-reload` and `systemctl enable --now smart-routing.service`:

| File | What |
|---|---|
| `/usr/local/bin/sr`, `/usr/local/bin/smart-routing-gui` | the program |
| `/etc/systemd/system/smart-routing.service` | the background service (hardened: no new privileges, strict system protection, only `/dev/net/tun`, a small capability set, `ExecStopPost=sr cleanup`) |
| `/etc/smart-routing/config.toml` | default settings, mode 0600 (never overwritten if it exists) |
| `/etc/smart-routing/users` | the uid that ran `sr install` (from `SUDO_UID`/`PKEXEC_UID`), allowed to change settings through the control socket |
| `/usr/share/applications/smart-routing.desktop` | the menu entry |
| `/usr/share/icons/hicolor/scalable/apps/smart-routing.svg` | the logo |

`sr install` also writes `/run/smart-routing/control.sock` at run time and `/var/lib/smart-routing/usage.json` for allowances.

The window and `sr proxy`, `sr download`, `sr speedtest` work without the service and without root. The service is what applies kernel routes and VPN mode; it owns `/etc/smart-routing/config.toml`, and the window sends changes over the control socket. On a first install, a config you already have in `~/.config/smart-routing/config.toml` is copied to `/etc/smart-routing/config.toml`; the installer then restarts the service so an older daemon cannot keep running.

Check it: `systemctl status smart-routing`, then `sr doctor` (or `sr doctor --fix`).

## macOS and Windows

```bash
cargo build --release --manifest-path rust/Cargo.toml
```

Run `target/release/sr proxy` (or the window's Proxy page) and point apps at `127.0.0.1:1080`. There is no installer or service on these systems, and `sr install`, `sr daemon` and `sr apply` say they are Linux only. This code has not been run on real macOS or Windows machines yet.

## Settings

With the service running, both the window and `sr` read and save through
`/run/smart-routing/control.sock`, and the service owns `/etc/smart-routing/config.toml` (0600).
Without the service, the first file that exists is used: `~/.config/smart-routing/config.toml`
(or `%APPDATA%` on Windows), then `/etc/smart-routing/config.toml`. Missing keys use defaults; a
file without `mode` starts in VPN mode on Linux and route mode elsewhere. The format is in
[the Rust workspace README](../rust/README.md#phone-as-an-extra-link).

## Update

```bash
git pull
./scripts/install.sh              # replaces the program, restarts the service and the window, keeps your config
```

## Remove

```bash
./scripts/uninstall.sh            # stops the service, runs `sudo sr uninstall`, removes ~/.local/bin copies; keeps settings
./scripts/uninstall.sh --purge    # also deletes /etc/smart-routing, /var/lib/smart-routing and ~/.config/smart-routing
```

Stopping the service runs `sr cleanup` through `ExecStopPost`, so routes return to normal
immediately; a crash does the same. `sudo sr uninstall` alone does the system part. A package is
removed with its package manager (`sudo apt remove smart-routing`, `sudo dnf remove
smart-routing`, `sudo pacman -R smart-routing`); `uninstall.sh` says which.
