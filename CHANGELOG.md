# Changelog

## 0.3.0 - 2026-12-02

The Rust workspace is 0.3.0, so an upgrade sorts after the last Python release (0.2.0).

- Speed test works again: it measures real adapters only (never a phone-proxy slot), skips connections that are off or kept for a proxy, reads a plain stream instead of a huge `Range` that Cloudflare answers with 403, and uses a 50 MB test file. `sr speedtest --links a,b` picks connections.
- Health can fix more: a prominent **Fix automatically** button for every fixable check (even one), a **Restart service** action, a clear "What to do" block for every problem, detection of an older (Python) daemon still running as the service, and `sr doctor --fix`.
- Phone proxies are pinned to the adapter that reaches them, so VPN mode's `sr0` routes cannot swallow the hop to the phone. The service's 15 s phone check pauses after 3 failures and resumes after 2 successes; the 120 s handshake stays as the deeper check.
- Scan reports the NetworkManager/USB-serial network name, and the Proxy page accepts a port for a trusted-network proxy.
- Home has a Sharing switch (off, route mode, VPN mode) and says "sharing" only when traffic is really shared.
- `sr install` now copies the user's own config on first install and restarts the service, so replacing an older daemon keeps the settings that were already in the window.
- Config no longer writes `proxies = []`/`apps = []`, so adding `[[proxies]]` or `[[apps]]` by hand is valid.
- New demo and screenshot modes (`--demo`, `--light`, `--screenshot FILE`) and refreshed images for Home (dark and light), Apps, Proxy, Settings and Health.

- Phone proxies follow proxy networks: `[[proxies]]` takes `networks` and `port` (or a fixed `addr`), finds the phone's gateway on the trusted network each round, probes it over that adapter, and reports "did not answer" in plain words. The adapter hosting a phone proxy is kept for the proxy alone.
- Domain names through a phone proxy travel to the phone (SOCKS5 ATYP 3 / HTTP CONNECT host), so a browser behind the local proxy uses the phone's mobile DNS instead of resolving names on the computer.
- App rules: `[[apps]]` picks the connections an app may use, an optional backup and a per-app speed cap. In VPN mode the app behind each new connection is found from `/proc` (systemd scope or executable) and the rule is applied at the scheduler; `sr apps` lists the rules.
- VPN mode on Linux: a local virtual adapter (`sr0`, `198.18.0.1/30`, MTU 9000) that every app uses. Each TCP connection and UDP association ends in the engine and is re-dialled over the link the scheduler picks, with no outside server. `/1` routes mean a crash cannot leave the machine offline.
- VPN mode balances IPv6 when every usable link has it and blocks it immediately otherwise, answers ping, pins a game's UDP source port, and pauses its routes while only one connection works (the adapter stays).
- New configs start in VPN mode on Linux; `sr mode vpn|routes|off` switches. The systemd unit is hardened (`NoNewPrivileges`, `ProtectSystem=strict`, `StateDirectory`, `RuntimeDirectory`, a small capability set and `/dev/net/tun` only).
- Health checks that `sr0` exists in VPN mode and warns when another VPN adapter is active.
- One engine: the background service now owns the scheduler, the local proxy and the config. The window and `sr` read a shared snapshot and send changes over `/run/smart-routing/control.sock`; anyone may read, while changes come from root or users listed in `/etc/smart-routing/users`.
- `sr on`, `sr off`, `sr mode routes|vpn`, `sr status`, `sr set-share` and `sr config` use the running service; without it they behave as before.
- Settings are keyed by the network (NetworkManager name, USB phone serial, then adapter), so a name, colour, share, cap or allowance stays with the phone or Wi-Fi network rather than the adapter.
- Connections have an optional display name, one of eight colours, and a data allowance per day, week or month. At 80% the service warns; at 100% the connection gets no new flows until the period resets. Usage is kept in `/var/lib/smart-routing/usage.json`.
- The config file is written 0600 because it can hold proxy passwords; the socket sends it with passwords replaced by a list of names, and changes are merged back on save.
- Health compares the window and service versions and says when the service is unreachable. Support reports also hide network names, USB serials, display names, the user name, the home path and IPv4-mapped IPv6 addresses.
- Use is separate from share: a connection can be switched off in the window and by `enabled = false`, and an old `share = 0` still means off. Shares no longer hide "Off" on the proxy path.
- Route mode now balances IPv6: a `-6` multipath default when every link has IPv6, or an immediate IPv4 fallback when they do not; `On` leaves IPv6 alone and `Off` always blocks.
- Route mode sets and restores the kernel's per-flow multipath hashing and loose `rp_filter`; Health checks both.
- `sr cleanup` removes our routes, the IPv6 blocks and our adapters and restores the kernel settings. The service unit runs it on stop and after a crash.
- Proxy: plain `http://` works through the HTTP proxy, a refused destination is reported at once instead of retried on every link, new connections are accepted without the old 100 ms delay, and adding a phone proxy applies without a restart.
- Scan only reports a proxy that answers SOCKS5 or HTTP `CONNECT`; a web page on port 8080 is no longer called a proxy.
- Phone detection reads the driver, device path and USB product name, so USB tethers named `enp…`/`enx…` are recognised; `rndis*` and `ipheth*` are connections.
- Health fixes run `/usr/local/bin/sr` only when it is owned by root; the bundled copy is used for the first install and says so.
- Probes run side by side, so one dead connection no longer delays the others.
- Downloader: probes 1 KiB, retries a 403 without Range, and rejects ranges whose version or size differs from the probe. A speed-test 429 says the server is limiting requests.
- "Set shares from this test" now switches balancing to those shares and says so.
- The welcome card marks steps from real state, and proxy kinds are shown as SOCKS5/HTTP instead of Rust debug text.
- `main` holds only this app: docs, code comments and test names no longer point to other versions; leftover tool caches and an unnamed screenshot are gone.
- Proxy: starts with the app; Scan finds a phone proxy on each connection's gateway (SOCKS5 or HTTP) and adds it on one click.
- Health: one-click fixes (install iproute2 for the detected distro, install or start the service) through polkit, plus Fix everything; Linux checks only on Linux, and non-systemd distros are told how to run the daemon.
- Health flags NetworkManager route scripts left by an earlier version (they fight the service) and moves them aside to /etc/smart-routing/legacy; `sr install` does the same. `sr scan` finds a phone proxy from the command line.
- Removed the Download page; `sr download` stays.
- Docs: every markdown file and GitHub template rewritten, with new screenshots. `sr --version` added.
- Cargo workspace in `rust/` (see `rust/README.md`): scheduler, daemon, SOCKS5 proxy, multi-link downloader, TOML config, installer and egui window.
- Phone proxy links. `[[proxies]]` in `config.toml` (SOCKS5 or HTTP, optional login) join the scheduler as phone links, with the 120 s probe and cool-down, and carry traffic through `sr proxy`.
- Window redesigned: dark theme, sidebar with Home (status headline, live speed graphs, per-link cards with share and speed-cap controls), Proxy (start/stop the local proxy in the window, copy-paste setup, add phone proxies), Download (multi-link downloads with progress) and Settings. Config saves go to the user's own file when the system file is not writable.
- Windows: the downloader no longer needs Unix-only file calls.
- CI runs fmt, clippy and tests on Linux, macOS and Windows.
- Window, second design pass: Inter and Phosphor icons built in, icon sidebar, status always shown as icon plus word, tinted status card, switches, segmented controls (share Off to 5×, IPv6), filled graphs with a legend and hover readout.
- Window: paper-white light mode and carbon dark mode with paper-white text (Settings → Appearance: Auto, Light, Dark), smaller type and tighter spacing.
- Speed test per connection and all together, with a button that sets shares from the result (`sr speedtest`, Speed test page).
- Health page and `sr doctor` / `sr report` (checks with a fix for each, support report with addresses masked); Activity page with desktop alerts for drops, returns and cool-downs; first-run welcome card; USB and Bluetooth phones (`usb*`, `rndis*`, `ipheth*`, `bnep*`) are detected as phone links automatically.
