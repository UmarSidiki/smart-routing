# Changelog

## Unreleased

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
