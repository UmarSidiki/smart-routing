# Smart Routing

**Use all your internet connections at once.**

[![CI](https://github.com/UmarSidiki/smart-routing/actions/workflows/ci.yml/badge.svg)](https://github.com/UmarSidiki/smart-routing/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/rust-1.83%2B-orange)
![Platforms](https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows-lightgrey)

Plug in Ethernet, join Wi-Fi, tether a phone. Smart Routing spreads your internet activity across all of them. You get more total speed, and if one connection drops, the others keep going. No outside server, no account, no data cap, and your traffic never passes through anyone else's machine.

![Smart Routing home screen](docs/images/home-dark.png)

> One program, written in Rust, with no runtime other than `ip` on Linux.

## What you get

- **VPN mode on Linux (the default for new installs):** a local virtual adapter that every app uses, with no outside server. Each new connection leaves on the connection that has room, so many downloads together use all of them; one connection still uses one link. Route mode (kernel multipath) and Off are a setting away.
- **App rules:** choose which connections one app may use, a backup connection for when they are down, and a speed cap for that app.
- **Data allowances:** give a connection a daily, weekly or monthly allowance. At 80% you are warned, and at 100% it gets no new flows until the period resets.
- **One answer on the first screen:** "Using 2 connections", or what to do if not. Status is always an icon plus a word, never only a color.
- **Automatic.** Plug a connection in or pull it out and the list updates by itself. USB and Bluetooth phones (`usb*`, `rndis*`, `ipheth*`, `bnep*`, and USB tethers named `enp…`/`enx…`) are recognised from their driver and get a cool-down so they do not overheat.
- **A dead connection is paused,** so nothing is sent into the void, and it rejoins by itself.
- **Shares and speed caps.** Give a faster connection a bigger share (1× to 5×, or off) and cap any connection in Mbit/s. Or let it weigh connections by measured speed.
- **A speed test** per connection and for all of them together, with one button that sets shares from the result.
- **A local proxy** (SOCKS5 and HTTP CONNECT on one port) that sends every new connection out through the link the scheduler picks. This is also how it works on macOS and Windows.
- **A multi-link downloader** that fetches one file over every connection at once, so a single big download is faster too.
- **Phone proxies.** A SOCKS5 or HTTP proxy app on a phone becomes one more link.
- **Game mode** (VPN mode): while a game or call runs on one connection, new connections use the others.
- **One download is one connection.** Without a server in the middle a single connection never spans links. Many connections at once use them all; for one big file use `sr download URL`, or enable parallel downloading in Chromium browsers (`chrome://flags/#enable-parallel-downloading`).
- **Health and support report.** Checks with a fix for each, and a report with IP and MAC addresses masked.
- **Alerts and Activity.** Desktop notifications when a connection drops, returns or cools down, and the same events listed in the app.
- **Light and dark.** Paper-white light mode and carbon dark mode, or follow your desktop.

## How it works

On Linux the engine runs in the background service and offers three sharing modes:

- **VPN mode** adds a virtual adapter (`sr0`) with `/1` routes, so every app goes through it without any change to the app. The engine ends each app connection locally and re-dials it over the connection the scheduler picks. No server, no account. It balances IPv6 when every connection has it, relays ping over a real link (so it fails honestly when the internet is down), keeps a game's UDP on one link, and steps aside when only one connection works.
- **Route mode** writes one weighted default route; the kernel spreads new flows over the connections. It is lighter, but cannot carry app rules or speed caps, and only works with kernel multipath.
- **Off** removes Smart Routing's routes and leaves normal routing alone.

The local proxy works in every mode and is how macOS and Windows bond: point a browser at it and every new connection is spread over your links. A phone proxy can be named by the Wi-Fi networks you trust, so it is found at that network's gateway even when the hotspot's address changes.

**What to expect.** Each activity (a download, a web page, a call) stays on one connection, so one browser download uses one link while many activities together use all of them. To speed up one big file, use `sr download`, which opens ranged requests over every link. Details are in [Architecture](docs/architecture.md).

## Install

You need [Rust](https://rustup.rs) 1.83 or newer and, on Linux, `ip` (iproute2). The installer tells you the right package command for apt, dnf, zypper, apk or pacman if `ip` is missing.

```bash
git clone https://github.com/UmarSidiki/smart-routing.git
cd smart-routing
./scripts/install.sh        # builds, then on Linux runs `sudo sr install` (program + background service)
```

Ready-made `.deb`, `.rpm`, Arch package, AppImage and `.tar.gz` for x86_64 and aarch64 are on the [Releases](https://github.com/UmarSidiki/smart-routing/releases) page; the packages start the background service when installed. The AppImage opens the window; `sudo ./Smart_Routing-*.AppImage sr install` adds the service. See [Packaging](docs/packaging.md). More detail, update and removal are in [Installation](docs/installation.md).

## First use

1. Open **Smart Routing** from your menu, or run `smart-routing-gui`. A welcome card lists three steps.
2. Connect a second network. Home shows **Using 2 connections**.
3. Open **Speed test**, press **Run speed test**, then **Set shares from this test**.
4. For browsers and apps, open **Proxy**, press **Start**, and point them at `127.0.0.1:1080`.

![Apps in the window](docs/images/apps.png)

## From a terminal

```bash
sr links                          # connections found
sr status                         # what the running service sees (add --json for scripts)
sr plan                           # the route it would apply
sr apply --dry-run                # preview, changes nothing
sr on | off | mode vpn|routes     # sharing mode
sr apps                           # app rules
sr speedtest                      # each connection, then all together
sr set-share wlan0 3              # bigger share for one link (0 turns it off)
sr download URL [-o FILE] [--links a,b]   # one file over several links
sr proxy [--listen ADDR]          # local SOCKS5 / HTTP proxy, no root
sr doctor                         # checks, with a fix for each problem
sr report                         # support report, addresses masked
sr config                         # print the settings in use
sudo sr cleanup                   # remove our routes and adapters, restore kernel settings
sudo sr install / uninstall       # Linux service
```

## Phone as an extra link

Run a SOCKS5 or HTTP proxy app on your phone (USB or Wi-Fi tethering), and add it to `config.toml`. The phone's address changes with every hotspot, so name the networks you trust instead of fixing an address:

```toml
[[proxies]]
name = "My phone"
kind = "socks5"          # or "http"
networks = ["Phone hotspot", "Home-5G"]   # NetworkManager connection names
port = 1080
user = "me"              # optional
pass = "secret"          # optional

# A fixed address still works:
# addr = "192.168.42.129:1080"
```

Joining a trusted network turns the proxy on when it answers at that network's gateway; leaving turns it off. While it is in use, that network carries only traffic to the proxy. The Proxy page can add one, and "Find my phone" offers to trust the network it was found on.

## If something is wrong

- Open **Health** in the app, or run `sr doctor`. Every problem has a **What to do** line, and anything the app can fix itself has a **Fix automatically** button (or `sr doctor --fix`).
- Read [Troubleshooting](docs/troubleshooting.md).
- To report a bug, run `sr report` and paste the result. It masks IPv4, IPv6 and MAC addresses.

## Privacy and safety

- The only network traffic it creates itself: a TCP connection to `1.1.1.1:443` and `8.8.8.8:443` (and IPv6 equivalents) over each connection to check it is online, with no data sent, and the speed test, which downloads from `speed.cloudflare.com`.
- No account, no telemetry, no relay server.
- The Linux background service runs as root because it changes routes. The proxy, downloader and window need no root. See [Security](docs/security.md).

## Status

Beta. The scheduler, downloader, proxy, control socket, VPN flows, config and diagnostics are covered by unit and integration tests, and CI runs format, clippy and tests on Linux, macOS and Windows. The route-mode and proxy paths have been run on real Linux hardware; VPN mode is new and must be exercised on hardware before a release. **The macOS and Windows code compiles but has not been run on a real Mac or Windows PC.** IPv6 balancing is automatic in route mode and VPN mode (only when every usable link has it).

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
| [Screenshots](docs/images) | Home dark/light, Apps, Proxy, Speed test, Settings, Health |

## Credits and license

MIT. See [LICENSE](LICENSE). The scheduler follows ideas from [net-merge](https://github.com/net-merge/net-merge) and the downloader from [plexo](https://github.com/anmolkapil/plexo). Fonts: [Inter](https://rsms.me/inter/) (OFL) and [Phosphor Icons](https://phosphoricons.com) (MIT). Libraries with notice requirements, including `tun-rs` and `ipstack` (Apache-2.0), are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
