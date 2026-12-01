# Architecture

## The idea

One computer often has several ways to the internet. Smart Routing uses them together without a
relay server. It picks a connection for each new **flow** (a download, a page load, a call) and
keeps that flow on it, so many flows together use every link while one flow stays stable.

There are three sharing modes on Linux:

- **VPN mode** (default for new installs): a virtual adapter `sr0` with `0.0.0.0/1`,
  `128.0.0.0/1` and IPv6 equivalents. Every app uses it. The engine ends each TCP connection and
  UDP association in this computer and re-dials it pinned to the connection the scheduler chose.
- **Route mode**: one weighted default route (`ip route replace default nexthop …`). The kernel
  spreads flows. It is lighter, but cannot carry phone proxies, app rules or speed caps.
- **Off**: Smart Routing's routes are removed and normal routing is left alone.

The local proxy (SOCKS5 and HTTP on one port) works in every mode. It is how macOS and Windows
bond, and how apps that take an explicit proxy use every link.

## One engine

The background service owns the engine: discovery, probes, the scheduler, route and VPN mode,
the local proxy, phone proxies, app lookup and data counting. The window and `sr` are clients.

```
window ─┐                        ┌── VPN mode: sr0, /1 routes, per-flow TCP/UDP
sr  ────┼─ /run/smart-routing/control.sock ─► ENGINE
        │  newline-delimited JSON             (scheduler, probes, proxies,
        │                                       allowances, app rules)
        └── snapshot + config view (no passwords)
```

- `/run/smart-routing/control.sock` is 0666. Anyone may read the snapshot and config; changes
  are accepted only from root or users listed in `/etc/smart-routing/users`, whose uid is read
  from the socket itself.
- `/etc/smart-routing/config.toml` is 0600 and written atomically by the service.
- Without the service (macOS, Windows, or Linux before `sr install`) the window runs the same
  engine in-process and produces the same snapshot type, with the local proxy only.

## Crates (`rust/crates`)

```
sr-core ──────────────┐  pure logic: scheduler, limits, allowances, download planner
sr-linux ─────────────┤  ip/sysfs discovery, plans, route commands, sysctls, network identity
sr-platform ──────────┤  Platform trait; pinned dialing; Linux route apply
sr-api ───────────────┤  control protocol types and the Unix-socket client
sr-daemon ────────────┤  the engine host: probes, events, service loop, control socket, usage
sr-proxy ─────────────┤  SOCKS5 + HTTP proxy, verified scan, upstreams and remote DNS
sr-vpn ───────────────┤  VPN mode: tun-rs + ipstack, TCP/UDP relays, IPv6 policy, auto-pause
sr-apps ──────────────┤  /proc net tables, inode to pid, cgroup ids, .desktop names
sr-dl ────────────────┤  ranged multi-link downloader and speed test
sr-config / sr-diag / sr-install
sr-cli (sr)   sr-gui (smart-routing-gui)   ← the two programs
```

`sr-core` takes a clock and an RNG as arguments, so it is tested without waiting or a network.
OS differences sit behind the `Platform` trait; adapters (processes, sockets, files) stay at the
edges. `unsafe` is forbidden workspace-wide.

## The scheduler (`sr-core`)

- **Weighted least-busy flows.** A new flow goes to the connection with the fewest open flows per
  unit of weight, or the person's shares when auto weights are off.
- **Use is separate from share.** A connection switched off gets no flows and no probes; a share
  of 0 in an older file also means off.
- **App rules.** `acquire_app` takes an allowed set of connections and a backup, used only when
  every chosen connection is down. A per-app token bucket sits on top of the link's cap.
- **Health.** Probes every 15 s while up, 4 s while down, 120 s for phone proxies; a failed probe
  while traffic is moving asks for a re-check instead of declaring the link down.
- **Phone cool-down and game mode.** A phone above its cool rate rests; a game's UDP source port
  stays on one link.
- **Data allowances.** Pure calendar logic (day, week and month keys) and per-period usage; at 80%
  a warning is emitted, at 100% the connection is no longer usable.

## The engine host (`sr-daemon`)

One round: read the config, discover adapters and their networks, resolve phone proxies (trusted
network gateway or fixed address), count allowances, probe what is due in parallel, feed the
scheduler, build the route plan and apply it under `/run/smart-multipath.lock`. `ip monitor`
events trigger an early round. After each round the service publishes a snapshot and saves usage
every 10 seconds and on stop.

Route mode sets per-flow multipath hashing and loose `rp_filter`, remembering the old values.
`sr cleanup` (and the unit's `ExecStopPost`) removes the routes, IPv6 blocks and `sr0`/`srp0` and
restores the kernel settings.

## VPN mode (`sr-vpn`)

`tun-rs` provides `sr0` (198.18.0.1/30, ULA IPv6, MTU 9000) and `ipstack` ends TCP connections
and UDP associations. Each accepted flow asks the app lookup for its rule, acquires a slot, and
dials the remote pinned to that link with `SO_BINDTODEVICE`. Bytes are counted in the scheduler
and paced by the link and app caps. UDP is one pinned socket per association (60 s idle, 30 s for
DNS); ICMP echo is answered. The routes are paused while fewer than two connections work and put
back three seconds after a second one does.

## The proxy (`sr-proxy`)

One port sniffs the first byte: SOCKS5 or HTTP. A real link is dialled pinned to its interface; a
phone proxy is reached through its SOCKS5/HTTP upstream. Plain `http://` requests in absolute
form are forwarded, so `http_proxy=` works. A refused destination is reported at once; other dial
failures move to another link with a cooldown. Domain names go to an upstream proxy (remote DNS);
direct links resolve locally and fall back to IPv4 when an IPv6 path is dead. `GET /stats`
returns per-link JSON. Scan only accepts SOCKS5 or an HTTP `CONNECT` reply.

## The window (`sr-gui`)

egui/eframe. `Backend` either talks to the service over the control socket or runs the engine
in-process, and publishes the same `sr-api::Snapshot`; the UI never blocks. `Model` keeps the
latest snapshot, per-link history, the config store, the activity feed and background jobs.
Pages are Home, Apps, Proxy, Speed test, Health, Activity and Settings. Every change saves at
once: through the socket when the service runs, otherwise to the user's 0600 config.

## Config (`sr-config`)

One TOML file: `mode`, `auto_weights`, `ipv6`, `game_mode`, `phone_cooling`, `cool_mbit`,
`proxy_listen`, `proxy_autostart`, `notifications`, `appearance`, `setup_done`, `[links.KEY]`
(`enabled`, `share`, `limit_mbit`, `name`, `color`, `allowance_gb`, `period`), `[[proxies]]`
(`networks`, `port`, optional `addr`, `user`, `pass`) and `[[apps]]` (`connections`, `backup`,
`limit_mbit`). Keys are the network (NetworkManager name or `usb:<serial>`), falling back to the
adapter name, so old files keep working.

## Decisions

- [0001: One engine in the service](adr/0001-one-engine-in-the-service.md)
- [0002: VPN mode is local and per flow](adr/0002-vpn-mode-is-local-and-per-flow.md)
- [0003: Settings follow the network](adr/0003-settings-follow-the-network.md)
