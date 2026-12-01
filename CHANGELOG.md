# Changelog

## Unreleased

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
