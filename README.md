# Smart Routing

**Use all your internet connections at once on Linux.**

[![CI](https://github.com/UmarSidiki/smart-routing/actions/workflows/ci.yml/badge.svg)](https://github.com/UmarSidiki/smart-routing/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/rust-1.82%2B-orange)
![Platforms](https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows-lightgrey)

Plug in Ethernet, join Wi-Fi, connect a phone by USB. Smart Routing spreads your internet activity across all of them. You get more total speed, and if one connection drops, the others keep going. No VPN, no account, no data cap, and your traffic never passes through anyone else's server.

![Smart Routing home screen](docs/images/home.png)

> **The Rust rewrite in [`rust/`](rust/README.md) is the current version:** one binary, no Python, any Linux distro with `ip`, plus macOS and Windows via the proxy. The old Python app lives on the [`legacy`](../../tree/legacy) branch.

## Who it is for

- **You have more than one way online.** A cable and Wi-Fi. Your phone's data next to your home internet. A second Wi-Fi adapter. A proxy.
- **You are not a networking person.** Home tells you in plain words whether it is working. You never have to read a routing table.
- **You are a power user.** Everything is a plain command, with JSON output, shares, logs and a support report.

## What you get

- **One answer on the first screen:** "Working, sharing 2 connections", or what to do if not.
- **Automatic.** Plug a connection in or pull it out, and the list updates by itself.
- **A connection with no internet is paused,** so nothing is sent into the void, and it comes back by itself.
- **Shares.** Give a faster connection a bigger share (1× to 5×), or press one button to set them from a speed test.
- **A speed test** per connection and for all of them together.
- **An optional proxy,** anywhere: a phone sharing its mobile data, another computer, or a server. It is never required.
- **Desktop alerts** for proxy problems, and the same news on Home if you miss one.
- **Safe by design:** a protected copy of the program runs with full permission, settings are read as checked data, every system file is backed up first, and one switch puts everything back to normal. See [Security](docs/security.md).

## How it works, in one minute

Linux can send traffic out through several connections at once, if you give it a route that lists them all. Smart Routing builds that route from the connections you have right now and keeps it up to date. Each new activity (a download, a web page, a video call) goes out through one of your connections, so many activities together use all of them.

A background service watches for changes, checks that each connection really reaches the internet, and applies the route. It is a small Python program that talks to the kernel through standard Linux tools. There is no relay server and no traffic passes through anyone else.

**What to expect.** Smart Routing spreads many activities across your connections. It does not split one activity in two. Many downloads, several apps or a torrent use everything. One big download in a browser uses one connection, so it is not faster. For one big file, use a downloader that opens many connections, such as `aria2c -x 16 -s 16 "<url>"`, qBittorrent or Motrix. If a site answers 403 or 429, lower 16 to 4.

## Install

### Arch Linux and CachyOS (AUR)

The package is `smart-routing-git`. The AUR listing is being prepared, so until it is live, build the same package straight from this repository:

```bash
git clone https://github.com/UmarSidiki/smart-routing.git
cd smart-routing/packaging/aur/smart-routing-git
makepkg -si
```

Once it is on the AUR, `yay -S smart-routing-git` (or `paru`) does the same. Then open **Smart Routing** from your menu. The setup guide opens by itself and asks for your password once.

### From source (any distribution with systemd and NetworkManager)

You need: Python 3.10+, PyQt6, `iproute2`, NetworkManager, `polkit` (for the password prompt) and systemd.

```bash
git clone https://github.com/UmarSidiki/smart-routing.git
cd smart-routing
./scripts/install.sh        # builds the Rust app into ~/.local/bin (needs Rust: rustup.rs)
sudo sr install             # Linux: start the routing service
```

The script builds the Rust app and adds `sr` and `smart-routing-gui`. 

### Flatpak

Not available yet. A Flatpak cannot change your computer's routes from inside its sandbox, so it can only show the window. See [Packaging](docs/packaging.md) for the plan.

More detail, and how to update or remove it, is in [Installation](docs/installation.md).

## First use

1. Open **Smart Routing**. The setup guide appears. Answer one question about a proxy ("Not sure" is fine) and press **Set up**.
2. Type your password when the system asks. That is the only time.
3. Home shows **Working**. To see it help, press **Test speed**.

![Settings](docs/images/settings.png)

## Everyday use

Home is the screen you need. The switch at the top turns Smart Routing on or off (off puts your computer back on normal internet). **Advanced settings** holds Connection details, Settings, Check and repair, and Activity.

From a terminal:

```bash
smart-routing status                  # what is happening now
smart-routing status --json           # the same, for scripts
smart-routing apply --dry-run         # preview, changes nothing
smart-routing speedtest               # each connection, then all together
smart-routing shares wlan0=3 eno1=1   # a bigger share for the faster one
smart-routing switch enp3s0 off       # keep one connection out
smart-routing off                     # back to normal internet (`smart-routing on` undoes it)
smart-routing logs -n 100             # recent activity
smart-routing report                  # a support summary for a bug report
```

Run `smart-routing --help` for every command. The commands and their `--json` output are a stable surface that other tools can rely on.

## Using a proxy

You do not need one. A proxy is one more way to reach the internet, and it can be anywhere: a phone sharing its mobile data through a proxy app (for example Easy Proxy), another computer, or a server. `tun2socks` turns it into a tunnel, and Smart Routing adds that tunnel as one more connection and stops it from looping.

- **A phone plugged in by USB, with its proxy running, next to your own Wi-Fi.** This works. Your Wi-Fi stays a normal connection. The cable only carries the proxy, so it stays out of the shared set and the phone's data is not counted twice.
- **A phone's Wi-Fi hotspot.** Same rules.
- **Starting the tunnel by itself.** In Settings, under **Proxy networks**, tick the networks where your proxy is, or press **Find my proxy** to check the networks you are connected to. Smart Routing never trusts a network by itself, because a stranger's network could run a proxy and see all your traffic.
- **If the proxy stops answering,** the tunnel is paused by itself and comes back when it answers again.

You need the `tun2socks` program for this (`yay -S tun2socks-bin` on Arch). The setup guide can install it.

## If something is wrong

- Press **Fix it** on Home, or open **Advanced settings, Check and repair**.
- Read [Troubleshooting](docs/troubleshooting.md).
- To report a bug, run `smart-routing report` and paste the result. It hides your Wi-Fi names, hardware addresses, public internet addresses and your user name.

## Privacy and safety

- Nothing is sent anywhere except two kinds of connection you can see and change. The speed test downloads from `speed.cloudflare.com` (change it in Settings). The connection check opens a plain TCP connection to `1.1.1.1:443` and `8.8.8.8:443` every 15 seconds over each connection, and sends no data. Turn it off with `HEALTH_CHECK="off"` in `~/.config/tun2socks/config.env`.
- It never stores your password. Anything that needs full permission asks through the system prompt (`pkexec`).
- Every system file it replaces is backed up first, and setup is safe to run again.
- **Remove everything** from Check and repair, or `smart-routing uninstall`. It keeps your own settings.

More in [Security](docs/security.md). To report a security problem privately, see [SECURITY.md](SECURITY.md).

## Status

Smart Routing is **beta software**: the core is well tested (unit tests, a GUI test run, and real-kernel tests in private network namespaces), but it is young. It targets **Linux with systemd and NetworkManager**. Alerts were checked on KDE Plasma and not yet on GNOME. IPv6 routing, `.deb` and `.rpm` packages, a Flatpak and translations are not done. A redesign of the screens (live picture, built-in guides, tips) is designed in [docs/design](docs/design/2026-12-01-ux-overhaul-design.md).

Windows and macOS are not supported. They have no kernel feature like this, so the project would have to be built differently there.

## Contributing

Contributions are welcome, from a typo to a feature. Start with [CONTRIBUTING.md](CONTRIBUTING.md). The words this project uses are in [CONTEXT.md](CONTEXT.md), and the rules for keeping it safe are in [AGENTS.md](AGENTS.md). By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md).

```bash
python3 -m venv --system-site-packages .venv && .venv/bin/pip install -e ".[gui,dev]"
.venv/bin/python -m pytest
```

## Documentation

| | |
|---|---|
| [Installation](docs/installation.md) | install, update, remove |
| [Troubleshooting](docs/troubleshooting.md) | when something is wrong |
| [Security](docs/security.md) | what runs with full permission, and why it is safe |
| [Architecture](docs/architecture.md) | how the pieces fit |
| [Requirements](docs/requirements.md) | what it must do, and what is done |
| [Packaging](docs/packaging.md) | AUR, Flatpak and other distributions |
| [Changelog](CHANGELOG.md) | what changed |

## License

MIT. See [LICENSE](LICENSE). Smart Routing uses [tun2socks](https://github.com/xjasonlyu/tun2socks) for the optional proxy tunnel, which is a separate project with its own license.
