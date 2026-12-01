# Smart Routing (Rust)

Cargo workspace. The scheduling logic is pure and tested without a network; the host-touching parts sit behind small adapters.

| Crate | Role |
|---|---|
| `sr-core` | Scheduler (weighted least-busy flows, auto weights, health, phone cool-down, game mode), speed limiter, download planner (range blocks, hedging, backoff). No I/O. |
| `sr-linux` | Link discovery from `ip -j`, route plan, `ip route` commands, weights file. |
| `sr-platform` | OS adapter (Linux, macOS, Windows): links, counters, pinned dialing, Linux route apply with its lock. |
| `sr-daemon` | Probes through each link, `ip monitor` events, the engine and service loop. |
| `sr-proxy` | Local SOCKS5 proxy: every new connection leaves through the link the scheduler picks. |
| `sr-dl` | Multi-link ranged downloader. |
| `sr-config` | TOML config shared by everything. |
| `sr-diag` | Health checks and the masked support report (`sr doctor`, `sr report`). |
| `sr-install` | Installer: binaries, systemd unit, config, desktop entry. |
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
sr status                      # what the scheduler sees
sr proxy                       # SOCKS5 on 127.0.0.1:1080, no root; set your browser to it
sr download URL [--links a,b]  # one file over all links at once
sr set-share wlan0 3           # 0 turns a link off
sr speedtest                   # each link, then all together
sr doctor                      # checks, with a fix for each
sr report                      # support report, addresses masked
sr config                      # print the config
sudo sr uninstall              # removes the program, keeps /etc/smart-routing/config.toml
```

The proxy port speaks SOCKS5 and HTTP `CONNECT`, so `https_proxy=http://127.0.0.1:1080` works too (plain `http://` forwarding is refused; use SOCKS5). `curl http://127.0.0.1:1080/stats` returns live per-link JSON. If a destination's IPv6 path is dead, it falls back to IPv4.

### Phone as an extra link

Turn on a SOCKS5 or HTTP proxy app on your phone (USB or Wi-Fi tethering), then list it in `config.toml`:

```toml
[[proxies]]
name = "phone"              # shown in `sr status` and the GUI
kind = "socks5"             # or "http"
addr = "192.168.42.129:1080" # IP:port, no hostname
user = "me"                 # optional
pass = "secret"             # optional
```

Proxies are probed every 120 s (phone cadence), cool down when `phone_cooling` is on, and take part in the scheduler and auto weights like any other link. They carry traffic only through `sr proxy` (they are never added to kernel routes). Restart `sr proxy` after adding or editing a `[[proxies]]` entry; domain names are resolved locally before being sent to the phone.

Config lives in `~/.config/smart-routing/config.toml` or `/etc/smart-routing/config.toml`; missing keys use defaults.

## macOS and Windows

Linux balances with kernel routes (`sr daemon`). macOS and Windows have no weighted multipath routes, so there the SOCKS5 proxy does the bonding: build with `cargo build --release`, then run `sr proxy` and point your browser or app at `127.0.0.1:1080`. `sr install`, `sr daemon` and `sr apply` are Linux-only and say so.

Status: the macOS and Windows code compiles (`cargo check --target x86_64-apple-darwin` / `x86_64-pc-windows-gnu` for every crate except `sr-cli` and `sr-dl`, which need a C cross-compiler for `ring`) and the parsers are tested on sample output, but it has not been run on a real Mac or Windows machine. Connections are pinned to a link with `IP_BOUND_IF` on macOS and by source address on Windows.

## Check

```sh
cd .. && ./scripts/test.sh     # fmt, clippy -D warnings, tests
```

## The window

`smart-routing-gui` has six pages: **Home** (status in plain words, live graphs, a card per connection with share Off/1×–5× and speed cap, a welcome card on first run), **Proxy** (starts with the app; copy the settings, add a phone proxy by hand or press Scan to find it), **Speed test** (each link, then all together, then set shares from the result), **Health** (checks with one-click fixes for a missing `ip`, an uninstalled or stopped service, and a Fix everything button; copy or save a masked support report), **Activity** (what changed, plus the service log on Linux) and **Settings** (switches, IPv6, appearance Auto/Light/Dark, proxy address). It edits the same `config.toml` the service reads.

`smart-routing-gui --page health` opens a page directly (names: home, proxy, speed-test, health, activity, settings). `./scripts/dev-run.sh` opens it from the source tree.
