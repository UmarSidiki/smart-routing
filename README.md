# Smart Routing

**Use all your internet connections at once.**

[![CI](https://github.com/UmarSidiki/smart-routing/actions/workflows/ci.yml/badge.svg)](https://github.com/UmarSidiki/smart-routing/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/rust-1.82%2B-orange)
![Platforms](https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows-lightgrey)

Plug in Ethernet, join Wi-Fi, tether a phone. Smart Routing spreads your internet activity across all of them. You get more total speed, and if one connection drops, the others keep going. No VPN, no account, no data cap, and your traffic never passes through anyone else's server.

![Smart Routing home screen](docs/images/home-dark.png)

> Smart Routing is written in Rust: one program, no Python, no runtime other than `ip` on Linux. The earlier Python version is kept on the [`legacy`](../../tree/legacy) branch, with its own docs.

## What you get

- **One answer on the first screen:** "Using 2 connections", or what to do if not. Status is always an icon plus a word, never only a color.
- **Automatic.** Plug a connection in or pull it out and the list updates by itself. USB and Bluetooth phones (`usb*`, `rndis*`, `ipheth*`, `bnep*`) are recognised as phones and get a cool-down so they do not overheat.
- **A dead connection is paused,** so nothing is sent into the void, and it rejoins by itself.
- **Shares and speed caps.** Give a faster connection a bigger share (1× to 5×, or off) and cap any connection in Mbit/s. Or let it weigh connections by measured speed.
- **A speed test** per connection and for all of them together, with one button that sets shares from the result.
- **A local proxy** (SOCKS5 and HTTP CONNECT on one port) that sends every new connection out through the link the scheduler picks. This is also how it works on macOS and Windows.
- **A multi-link downloader** that fetches one file over every connection at once, so a single big download is faster too.
- **Phone proxies.** A SOCKS5 or HTTP proxy app on a phone becomes one more link.
- **Game mode,** which keeps one game's UDP traffic on one connection.
- **Health and support report.** Checks with a fix for each, and a report with IP and MAC addresses masked.
- **Alerts and Activity.** Desktop notifications when a connection drops, returns or cools down, and the same events listed in the app.
- **Light and dark.** Paper-white light mode and carbon dark mode, or follow your desktop.

## How it works

On Linux, the daemon builds one default route that lists all your working connections with their weights, and keeps it up to date as connections come and go. It checks every few seconds that each connection really reaches the internet. Each new activity (a download, a web page, a call) leaves through one connection, so many activities together use all of them.

Windows and macOS have no weighted multipath routes. There, the local proxy does the bonding: apps that use it get each new connection spread over your links.

**What to expect.** Kernel routing spreads many activities across your connections. It does not split one activity in two, so one browser download uses one connection. To speed up one big file, use `sr download`, which opens ranged requests over every link. Details are in [Architecture](docs/architecture.md).

## Install

You need [Rust](https://rustup.rs) 1.82 or newer and, on Linux, `ip` (iproute2). The installer tells you the right package command for apt, dnf, zypper, apk or pacman if `ip` is missing.

```bash
git clone https://github.com/UmarSidiki/smart-routing.git
cd smart-routing
./scripts/install.sh        # builds, installs sr and smart-routing-gui into ~/.local/bin
sudo ~/.local/bin/sr install   # Linux: places the program, enables the background service
```

Packages for AUR, `.deb`, `.rpm` and Flatpak are not available yet; see [Packaging](docs/packaging.md). More detail, update and removal are in [Installation](docs/installation.md).

## First use

1. Open **Smart Routing** from your menu, or run `smart-routing-gui`. A welcome card lists three steps.
2. Connect a second network. Home shows **Using 2 connections**.
3. Open **Speed test**, press **Run speed test**, then **Set shares from this test**.
4. For browsers and apps, open **Proxy**, press **Start**, and point them at `127.0.0.1:1080`.

![Settings](docs/images/settings.png)

## From a terminal

```bash
sr links                          # connections found
sr status                         # what the scheduler sees (add --json for scripts)
sr plan                           # the route it would apply
sr apply --dry-run                # preview, changes nothing
sr speedtest                      # each connection, then all together
sr set-share wlan0 3              # bigger share for one link (0 turns it off)
sr download URL [-o FILE] [--links a,b]   # one file over several links
sr proxy [--listen ADDR]          # local SOCKS5 / HTTP CONNECT proxy, no root
sr doctor                         # checks, with a fix for each problem
sr report                         # support report, addresses masked
sr config                         # print the settings in use
sudo sr install / uninstall       # Linux service
```

## Phone as an extra link

Run a SOCKS5 or HTTP proxy app on your phone (USB or Wi-Fi tethering), and add it to `config.toml`:

```toml
[[proxies]]
name = "phone"
kind = "socks5"              # or "http"
addr = "192.168.42.129:1080" # IP:port
user = "me"                  # optional
pass = "secret"              # optional
```

It is probed every 120 s, cools down when `phone_cooling` is on, takes part in shares and auto weights, and carries traffic through `sr proxy`. It is never added to kernel routes. The Proxy page in the app can add one without editing the file.

## If something is wrong

- Open **Health** in the app, or run `sr doctor`. Each problem comes with the command that fixes it.
- Read [Troubleshooting](docs/troubleshooting.md).
- To report a bug, run `sr report` and paste the result. It masks IPv4, IPv6 and MAC addresses.

## Privacy and safety

- The only network traffic it creates itself: a TCP connection to `1.1.1.1:443` and `8.8.8.8:443` (and IPv6 equivalents) over each connection to check it is online, with no data sent, and the speed test, which downloads from `speed.cloudflare.com`.
- No account, no telemetry, no relay server.
- The Linux background service runs as root because it changes routes. The proxy, downloader and window need no root. See [Security](docs/security.md).

## Status

Beta. The scheduler, downloader, proxy, config and diagnostics are covered by unit and integration tests, and CI runs format, clippy and tests on Linux, macOS and Windows. The Linux route code has been run on real hardware. **The macOS and Windows code compiles but has not been run on a real Mac or Windows PC.** IPv6 balancing is automatic (only when every link has it).

## Contributing

Start with [CONTRIBUTING.md](CONTRIBUTING.md). The words this project uses are in [CONTEXT.md](CONTEXT.md), and the rules for keeping it safe are in [AGENTS.md](AGENTS.md). By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md).

```bash
./scripts/test.sh     # fmt, clippy -D warnings, tests
```

## Documentation

| | |
|---|---|
| [Installation](docs/installation.md) | install, update, remove |
| [Troubleshooting](docs/troubleshooting.md) | when something is wrong |
| [Security](docs/security.md) | what runs with full permission, and why |
| [Architecture](docs/architecture.md) | how the pieces fit |
| [Requirements](docs/requirements.md) | what it must do, and what is done |
| [Packaging](docs/packaging.md) | distribution packages |
| [Rust workspace](rust/README.md) | crate map, build, config |
| [Changelog](CHANGELOG.md) | what changed |

## Credits and license

MIT. See [LICENSE](LICENSE). The scheduler follows ideas from [net-merge](https://github.com/net-merge/net-merge) and the downloader from [plexo](https://github.com/anmolkapil/plexo). Fonts: [Inter](https://rsms.me/inter/) (OFL) and [Phosphor Icons](https://phosphoricons.com) (MIT), licenses in `rust/crates/sr-gui/assets/`.
