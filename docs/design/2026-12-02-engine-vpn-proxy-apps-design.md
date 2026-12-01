# Design: one engine, VPN mode, proxy networks, app rules

Status: approved 2026-12-02. Built in phases; each phase ends with `./scripts/test.sh` green, a
changelog line and its own commit.

## Goals

- Share every app's traffic over all connections without an outside server (**VPN mode**), next
  to the existing kernel **route mode** and the **local proxy**.
- One **engine** that every front end shares, run by the background service; the window and `sr`
  are its clients.
- Phone proxies that follow the networks you trust (**proxy networks**) instead of a fixed
  address, used by every app.
- Per-app choice of connections (**app rules**), Linux first.
- Your own name, colour and **data allowance** per connection, following the network rather
  than the adapter.
- Fix the defects found in the review below, and bring the window and every document in line.

Terms are defined in [CONTEXT.md](../../CONTEXT.md). Decisions that are hard to reverse are in
[docs/adr](../adr/).

## Defects found in the review

1. Settings saved by the window never reach the Linux service: `sr install` writes a root-owned
   0644 `/etc/smart-routing/config.toml`, the window falls back to `~/.config/...`, and the
   service reads only `/etc`.
2. "Off" and shares are ignored on the proxy path: share 0 is clamped to weight 1, and automatic
   balancing overwrites shares.
3. Route mode writes only an IPv4 default route, so IPv6 traffic bypasses balancing.
4. The multipath hash policy (`fib_multipath_hash_policy=1`) and loose `rp_filter` are never set,
   so every connection to one server uses the same link.
5. Phone proxies added in the window fail until the proxy restarts (the dialer copies the
   upstream list at start).
6. A phone proxy's address is fixed, but phone hotspots change subnet.
7. The proxy's accept loop sleeps 100 ms between polls, delaying new connections.
8. Plain `http://` requests through the HTTP proxy are refused.
9. Scan labels anything answering on 8080/8000 an HTTP proxy.
10. Phone detection misses `enp…u…`/`enx…` USB tethers; `rndis*`/`ipheth*` are not connections.
11. The window runs a second engine next to the service, so it can disagree with what is routed.
12. Health fixes can run a user-writable `sr` as root.
13. Probes run one link after another.
14. Game mode has no effect: nothing ever tracks UDP or passes an app port to the scheduler.
15. `sr status` prints a fresh, empty engine instead of the running service.
16. The downloader probes with `bytes=0-0` and does not check that ranges come from one file
    version; a speed-test 429 reads as a generic failure.

## Architecture

```
            window ──┐                    ┌── VPN mode: virtual adapter sr0 (all apps, TCP+UDP)
 sr (CLI) ───────────┼─ control socket ─► │── route mode: kernel multipath route (+ srp0 for a phone proxy)
                     │                    │── local proxy: SOCKS5 + HTTP on 127.0.0.1:1080
                     │      ENGINE        │
                     │  scheduler, probes, phone proxies, app rules, allowances, usage
                     │                    └── egress: sockets pinned to each connection
```

- The engine runs in the background service. Without the service (macOS, Windows, or Linux
  before `sr install`) the window runs the same engine in-process for the local proxy only.
- The service owns `/etc/smart-routing/config.toml` (0600). Clients change it through the control
  socket (`/run/smart-routing/control.sock`): anyone may read status; changes come from root and
  the users listed in `/etc/smart-routing/users`.
- A connection's settings are keyed by its network: the NetworkManager connection name for Wi-Fi
  and wired profiles, `usb:<serial>` for a USB phone, else the adapter name. Old adapter-keyed
  entries keep working as the fallback.

## Phases

1. **Fix what is broken today**: Use separate from share; multipath sysctls; route-mode IPv6
   (multipath v6 when every link has it, otherwise `unreachable ::/1` and `8000::/1` in Auto);
   `sr cleanup` on stop; blocking accept; plain HTTP forwarding; upstream hot reload; verified
   scan; sysfs-based kinds; trusted `sr` for fixes; parallel probes; downloader hardening; speed
   test wording; small window fixes.
2. **One engine**: `sr-api` protocol crate, control socket, window and CLI as clients, network
   identity, display names and colours, data allowances, report masking of network names.
3. **VPN mode (Linux)**: `sr-vpn` with `tun-rs` and `ipstack` on tokio; `sr0` at MTU 9000 with
   `/1` routes; IPv6 policy; pinned TCP, UDP and ICMP echo egress; game mode on UDP associations;
   auto-pause; mode manager; hardened systemd unit.
4. **Proxy mode**: proxy networks, gateway address and port probe over the network's adapter,
   the network kept for the proxy, health over the adapter and through the proxy, remote DNS,
   system-wide use in both modes (`srp0` in route mode), events and alerts, scan that offers to
   trust a network.
5. **App rules (Linux)**: `sr-apps` finds a flow's app from `/proc`; rules choose connections, a
   backup connection and a cap; Apps page; `sr apps`.
6. **Window pass**: sharing switch and mode, connection rows with names, colours and allowance
   bars, connection editor, Apps page, reorganised Proxy page, autosaving Settings, Activity
   filters, grouped Health, contrast test, `--demo` and `--screenshot` for docs images.
7. **Docs**: every `.md` rewritten against the finished code; third-party notices; version 0.3.0.

## Verification

- Pure unit tests with an injected clock for every rule above; loopback integration tests for the
  proxy, the control socket and phone proxies.
- Kernel tests in private network namespaces (`unshare -Urn`) for VPN mode, route mode, cleanup
  and the phone adapter; they never touch the host's routes, config or journal.
- The window checked page by page with `--demo` in light and dark.

## Not in scope

- Making one single connection faster through a server (it needs a relay; VPN mode is local).
- VPN mode and app rules on macOS and Windows (they keep the local proxy).
- Slow mode, a Download page, a browser extension, per-app allowances, a tray icon, packages.
