# Installation

## What you need

Smart Routing targets Linux with **systemd** and **NetworkManager**.

| Needed | Why | Arch package | Debian / Ubuntu | Fedora |
|---|---|---|---|---|
| Python 3.10 or newer | the program | `python` | `python3` | `python3` |
| PyQt6 | the window | `python-pyqt6` | `python3-pyqt6` | `python3-pyqt6` |
| iproute2 (`ip`) | reads and sets routes | `iproute2` | `iproute2` | `iproute` |
| NetworkManager | network changes, saved networks | `networkmanager` | `network-manager` | `NetworkManager` |
| polkit (`pkexec`) | the password prompt | `polkit` | `policykit-1` | `polkit` |
| systemd | the background service, `busctl` | `systemd` | `systemd` | `systemd` |

Optional:

| Optional | For | Arch package |
|---|---|---|
| `tun2socks` | using a proxy as a connection | `tun2socks-bin` (AUR) |
| `iw` | showing Wi-Fi network names | `iw` |
| `libnotify` | a desktop banner fallback in the proxy hook | `libnotify` |

Only Arch and CachyOS have been tested on real hardware. Other distributions should work if the table above is satisfied. Please report what you find.

## Option 1: Arch Linux and CachyOS (AUR package)

The package is `smart-routing-git`. Until it is listed on the AUR, build it straight from this repository:

```bash
git clone https://github.com/UmarSidiki/smart-routing.git
cd smart-routing/packaging/aur/smart-routing-git
makepkg -si
```

Once it is listed: `yay -S smart-routing-git` (or `paru -S smart-routing-git`).

This installs the program under `/usr`, a menu entry and an icon. Remove it with `sudo pacman -R smart-routing-git`.

## Option 2: from source, for the current user

```bash
git clone https://github.com/UmarSidiki/smart-routing.git
cd smart-routing
./scripts/install.sh            # add --no-open to skip opening the app
```

The script:

- installs missing system packages on Arch (on other systems it tells you what to add),
- makes a private Python environment in `~/.local/share/smart-routing/venv` (Arch does not allow `pip install --user` into the system Python),
- adds `smart-routing` and `smart-routing-gui` to `~/.local/bin`, a menu entry and an icon,
- opens the app.

It is safe to run again.

## First run and Setup

Open **Smart Routing**. On first launch the setup guide opens by itself. It asks one question about a proxy and then runs **Setup**, which asks for your password once.

Setup installs, with a backup of anything it replaces:

- a protected, root-owned copy of the program and a small helper, so that actions that need full permission never run code from your home folder (only for source installs; a package already lives in a root-owned place),
- the background service (`smart-routing.service`) and the alert watcher,
- the NetworkManager hook, the sysctl settings and the `smart-routing` command in `/usr/local/bin`,
- if you use a proxy: the tunnel service and the proxy hook.

It never overwrites your settings in `~/.config/tun2socks/`.

Prefer the terminal?

```bash
smart-routing check                   # what is missing
smart-routing setup --dry-run         # preview, changes nothing
smart-routing setup --install-deps    # do it (asks for your password)
smart-routing verify                  # does the computer match the plan?
```

## Updating

Install the new version the same way (`git pull` and `./scripts/install.sh`, or update the package). Then run **Setup** again, from Check and repair, so the protected copy matches. Check and repair tells you when it is out of date.

## Removing

- **In the app:** Advanced settings, Check and repair, **Remove Smart Routing from this computer**. It previews first, undoes Setup, and keeps your settings.
- **From a terminal:** `smart-routing uninstall`, then for a source install `./scripts/uninstall.sh` (or `./scripts/uninstall.sh --all` to do both).
- **AUR package:** `sudo pacman -R smart-routing-git`.

Your settings in `~/.config/tun2socks/` are always kept.

## Developers

See [CONTRIBUTING.md](../CONTRIBUTING.md). Running `./scripts/dev-run.sh` starts the app from the source folder and lets its password-protected buttons run your edits. Use it only on a machine you control.
