# Installation

## Requirements

| | Linux | macOS | Windows |
|---|---|---|---|
| Rust 1.82+ (to build) | yes, from [rustup.rs](https://rustup.rs) | yes | yes |
| `ip` (iproute2) | yes, the only runtime dependency | no | no |
| systemd | for the background service | no | no |
| root | `sr install`, `sr daemon`, `sr apply` only | no | no |

On Linux the installer names the right package command if `ip` is missing: `sudo apt install iproute2`, `sudo dnf install iproute`, `sudo zypper install iproute2`, `doas apk add iproute2` or `sudo pacman -S iproute2`.

## Linux

```bash
git clone https://github.com/UmarSidiki/smart-routing.git
cd smart-routing
./scripts/install.sh              # builds in release mode, copies sr and smart-routing-gui to ~/.local/bin
sudo ~/.local/bin/sr install      # installs the background service
```

`sr install` places these files, then runs `systemctl daemon-reload` and `systemctl enable --now smart-routing.service`:

| File | What |
|---|---|
| `/usr/local/bin/sr`, `/usr/local/bin/smart-routing-gui` | the program |
| `/etc/systemd/system/smart-routing.service` | the background service |
| `/etc/smart-routing/config.toml` | default settings (never overwritten if it exists) |
| `/usr/share/applications/smart-routing.desktop` | the menu entry |

The window and `sr proxy`, `sr download`, `sr speedtest` work without the service and without root. The service is what applies kernel routes.

Check it: `systemctl status smart-routing`, then `sr doctor`.

## macOS and Windows

```bash
cargo build --release --manifest-path rust/Cargo.toml
```

Run `target/release/sr proxy` (or the window's Proxy page) and point apps at `127.0.0.1:1080`. There is no installer or service on these systems, and `sr install`, `sr daemon` and `sr apply` say they are Linux only. This code has not been run on real macOS or Windows machines yet.

## Settings

The window and the service read the same TOML file. The first one that exists is used: `~/.config/smart-routing/config.toml` (or `%APPDATA%` on Windows), then `/etc/smart-routing/config.toml`. The window saves to your own file when the system file is not writable. Missing keys use defaults.

## Update

```bash
git pull
./scripts/install.sh
sudo ~/.local/bin/sr install      # replaces the program, keeps your config
sudo systemctl restart smart-routing
```

## Remove

```bash
sudo sr uninstall                 # removes the program, the unit and the menu entry; keeps /etc/smart-routing/config.toml
./scripts/uninstall.sh            # removes the copies in ~/.local/bin
```

Delete `/etc/smart-routing/` and `~/.config/smart-routing/` by hand if you also want the settings gone. Routes return to normal when the service stops and the network reconnects.
