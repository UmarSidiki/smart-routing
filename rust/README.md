# Smart Routing (Rust)

Cargo workspace. The scheduling logic is pure and tested without a network; the host-touching parts sit behind small adapters.

| Crate | Role |
|---|---|
| `sr-core` | Scheduler (weighted least-busy flows, auto weights, health, phone cool-down, game mode, app allowed sets and backups), speed limiter (per link and per app), data-allowance calendar and usage, download planner (range blocks, hedging, backoff). No I/O. |
| `sr-linux` | Link discovery from `ip -j` and sysfs, route plan, `ip route` commands, kernel settings, network identity (NetworkManager names and USB serials), weights file. |
| `sr-platform` | OS adapter (Linux, macOS, Windows): links, counters, pinned dialing, Linux route apply with its lock. |
| `sr-api` | The control protocol: one snapshot, one config view (passwords redacted) and one command set, plus the Unix-socket client. |
| `sr-daemon` | One engine: probes through each link, `ip monitor` events, the service loop, the control socket, usage counting and the snapshot every front end reads. |
| `sr-proxy` | Local SOCKS5 + HTTP proxy: every new connection leaves through the link the scheduler picks. Plain HTTP forwarding, verified scan, hot-reloaded upstreams and remote DNS through a phone. |
| `sr-vpn` | VPN mode: `sr0`, `/1` routes, per-flow TCP/UDP relays, ICMP echo, IPv6 policy and auto-pause. Linux only (empty stub elsewhere). |
| `sr-apps` | Which app owns a flow: `/proc/net` tables, socket inode to pid, cgroup scope ids and `.desktop` names. Pure parsers with fixtures. |
| `sr-dl` | Multi-link ranged downloader. |
| `sr-config` | TOML config shared by everything: links (network-keyed), proxies (proxy networks), app rules, mode. |
| `sr-diag` | Health checks and the masked support report (`sr doctor`, `sr report`). |
| `sr-install` | Installer: binaries, hardened systemd unit, config (0600), users file, desktop entry. |
| `sr-cli` | The `sr` command. |
| `sr-gui` | The `smart-routing-gui` window (egui). |

## Build and run

```sh
cargo build --release          # needs Rust 1.83+; install with https://rustup.rs
sudo target/release/sr install # copies sr + GUI to /usr/local/bin, enables the service
```

The only runtime dependency is `ip` (iproute2); the installer tells you the package command for apt, dnf, zypper, apk or pacman if it is missing.

```sh
sr links                       # connections found
sr status                      # the running service's live view
sr on | off | mode vpn|routes  # sharing mode (the service applies it)
sr apps                        # app rules
sr proxy                       # SOCKS5 + HTTP on 127.0.0.1:1080, no root
sr download URL [--links a,b]  # one file over all links at once
sr set-share wlan0 3           # 0 turns a link off
sr speedtest [URL] [--links a,b] # each link, then all together
sr doctor [--fix]              # checks, what to do, and apply the automatic fixes
sr report                      # support report, addresses masked
sr config                      # print the config
sudo sr cleanup                # remove our routes/adapters, restore kernel settings
sudo sr uninstall              # removes the program, keeps /etc/smart-routing/config.toml
```

When the service runs, `sr status`, `set-share`, `config`, `apps`, `on`, `off` and `mode` go through `/run/smart-routing/control.sock`; without it they read or write the config file. The proxy port speaks SOCKS5 and HTTP, so `https_proxy` and `http_proxy=http://127.0.0.1:1080` both work. `curl http://127.0.0.1:1080/stats` returns live per-link JSON. If a destination's IPv6 path is dead, it falls back to IPv4.

### Phone as an extra link

Turn on a SOCKS5 or HTTP proxy app on your phone (USB or Wi-Fi tethering), then list the networks you trust in `config.toml`:

```toml
[[proxies]]
name = "Pixel 8"            # shown in `sr status` and the GUI
kind = "socks5"             # or "http"
networks = ["Pixel 8 hotspot", "Home-5G"]  # NetworkManager connection names
port = 1080
user = "me"                 # optional
pass = "secret"             # optional

# A fixed address also works:
# addr = "192.168.42.129:1080"
```

Each round the engine finds the adapter on a trusted network, probes the proxy at that network's gateway over that adapter, and keeps the adapter for the proxy alone. Phone proxies are probed every 120 s, cool down when `phone_cooling` is on, and take part in shares and auto weights. Domain names go to the phone, so its mobile DNS is used. Changes apply without restarting the proxy.

Config lives in `~/.config/smart-routing/config.toml` or `/etc/smart-routing/config.toml` (0600); missing keys use defaults. A config without `mode` starts in VPN mode on Linux and route mode elsewhere.

```toml
mode = "vpn"                # or "route" / "off"
[links."Home-5G"]           # keyed by network, adapter name falls back
name = "Fast Wi-Fi"
color = "teal"
share = 3
limit_mbit = 80.0
allowance_gb = 20.0
period = "week"             # day | week | month

[[apps]]
id = "org.mozilla.firefox"
connections = ["Home-5G"]
backup = "Pixel 8 hotspot"
limit_mbit = 100.0
```

## macOS and Windows

Linux balances with kernel routes (`sr daemon`). macOS and Windows have no weighted multipath routes, so there the SOCKS5 proxy does the bonding: build with `cargo build --release`, then run `sr proxy` and point your browser or app at `127.0.0.1:1080`. `sr install`, `sr daemon` and `sr apply` are Linux-only and say so.

Status: the macOS and Windows code compiles (`cargo check --target x86_64-apple-darwin` / `x86_64-pc-windows-gnu` for every crate except `sr-cli` and `sr-dl`, which need a C cross-compiler for `ring`) and the parsers are tested on sample output, but it has not been run on a real Mac or Windows machine. Connections are pinned to a link with `IP_BOUND_IF` on macOS and by source address on Windows.

## Check

```sh
cd .. && ./scripts/test.sh     # fmt, clippy -D warnings, tests
```

## The window

`smart-routing-gui` has seven pages: **Home** (status in plain words, live graphs, a card per connection with its name, colour, Use switch, share, speed cap and allowance), **Apps** (per-app connection rules, backup and cap), **Proxy** (starts with the app; copy the settings, add a phone proxy by address or trusted network, press Scan to find one), **Speed test** (each link, then all together, then set shares from the result), **Health** (checks with a **Fix automatically** button and a What-to-do line for each problem, version match, VPN adapter and kernel settings; copy or save a masked support report), **Activity** (what changed, with All/Problems/Phone filters) and **Settings** (mode, switches, IPv6, appearance; changes save at once). With the service running the window reads and writes through its control socket; without it, the window runs the proxy itself over the user's config.

`smart-routing-gui --page health` opens a page directly (names: home, apps, proxy, speed-test, health, activity, settings). `./scripts/dev-run.sh` opens it from the source tree.
