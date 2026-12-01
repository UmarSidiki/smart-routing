# Architecture

## The idea

Linux can send traffic through several connections at once if the default route lists them all with weights (`ip route replace default nexthop via A dev X weight 3 nexthop via B dev Y weight 1`). The kernel then spreads **flows** across those next hops. Smart Routing builds that route from the connections you have now and keeps it current. Because it is per flow, one TCP stream uses one connection. For one big file, the downloader splits it into ranged requests across links. Where the OS has no such route (macOS, Windows), the local proxy picks the link for each new connection instead.

## Crates (`rust/crates`)

```
sr-core ──────────────┐  pure logic, no I/O
  scheduler  limiter  download planner
sr-linux ─────────────┤  ip -j discovery, route plan, route commands, weights file
sr-platform ──────────┤  Platform trait: Linux / macOS / Windows
sr-daemon ────────────┤  probes, `ip monitor`, engine, service loop
sr-proxy ─────────────┤  SOCKS5 + HTTP CONNECT, phone-proxy upstreams
sr-dl ────────────────┤  ranged multi-link downloader, speed test
sr-config / sr-diag / sr-install
sr-cli (sr)   sr-gui (smart-routing-gui)   ← the two programs
```

Layers: transport (proxy, CLI, window) → business logic (`sr-core`, `sr-daemon`) → adapters (`sr-platform`, `sr-linux`, sockets, files). `sr-core` takes a clock and an RNG as arguments, so it is tested without waiting or a network.

## The scheduler (`sr-core`)

- **Weighted least-busy flows.** A new flow goes to the connection with the fewest open flows per unit of weight.
- **Weights** are the shares you set, or, with "balance by measured speed", follow what each link carries.
- **Health.** A connection is Up, Down or Unknown. Probes run every 15 s while up, 4 s while down, 120 s for phone proxies. A failed probe while carrying traffic asks for a re-check rather than declaring it down.
- **Phone cool-down.** A phone slot above `cool_mbit` for long enough rests for a while.
- **Game mode.** UDP flows from one app stay on one link.
- **Speed caps.** Token buckets per link.
- **IPv6** is balanced only when every link has it (`ipv6 = "auto"`).

## The Linux daemon (`sr-daemon`)

`sr daemon` loops: discover links (`ip -j`), probe each through its own interface, build a **plan** (`sr-linux`), and apply it (`sr-platform`) under a lock (`/run/smart-multipath.lock`). `ip monitor` events trigger an early round. Only the default route is managed; other routes are left alone.

## The proxy (`sr-proxy`)

One TCP port speaks SOCKS5 and HTTP CONNECT. For each request the scheduler picks a slot; a real link is dialed pinned to its interface (or source address), a phone proxy is reached through its SOCKS5 or HTTP upstream. `GET /stats` returns per-link JSON. The proxy runs without root. If a destination's IPv6 path is dead it falls back to IPv4.

## The downloader (`sr-dl`)

Probes the file (size, range support), splits it into blocks, and gives every link its own stream before any link gets a second. A slow block is **hedged** on a faster link. Failed blocks retry with backoff. The writer uses positional writes, so blocks land in place. `sr-dl::speedtest` reuses the same pinned fetcher to measure each link, then all together.

## The window (`sr-gui`)

egui/eframe. A `Backend` runs the engine on a worker thread and publishes snapshots; the UI never blocks on it. A `Model` keeps the latest snapshot, per-link history, the config store, the activity feed and background jobs (speed test, health check). Pages (Home, Proxy, Download, Speed test, Health, Activity, Settings) are plain functions over the model. `theme.rs` holds the paper and carbon palettes and the embedded Inter and Phosphor fonts.

## Config (`sr-config`)

One TOML file shared by the service and the window: `auto_weights`, `ipv6`, `game_mode`, `phone_cooling`, `cool_mbit`, `proxy_listen`, `notifications`, `appearance`, `setup_done`, `[links.NAME]` (`share`, `limit_mbit`) and `[[proxies]]`.
