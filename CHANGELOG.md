# Changelog

## Unreleased (next)

- Proxy: starts with the app; Scan finds a phone proxy on each connection's gateway (SOCKS5 or HTTP) and adds it on one click.
- Health: one-click fixes (install iproute2 for the detected distro, install or start the service) through polkit, plus Fix everything; Linux checks only on Linux, and non-systemd distros are told how to run the daemon.
- Health flags the Python version's NetworkManager route scripts (they fight the service) and moves them aside to /etc/smart-routing/legacy; `sr install` does the same. `sr scan` finds a phone proxy from the command line.
- Removed the Download page; `sr download` stays.

## Unreleased

- Docs: every markdown file and GitHub template rewritten for the Rust app, with new screenshots. The Python-era docs and design notes stay on the `legacy` branch. `sr --version` added.
- Rust rewrite in `rust/` (see `rust/README.md`): scheduler, daemon, SOCKS5 proxy, multi-link downloader, TOML config, installer and egui GUI.
- Rust: phone proxy links. `[[proxies]]` in `config.toml` (SOCKS5 or HTTP, optional login) join the scheduler as phone links, with the 120 s probe and cool-down, and carry traffic through `sr proxy`.
- Rust GUI redesigned: dark theme, sidebar with Home (status headline, live speed graphs, per-link cards with share and speed-cap controls), Proxy (start/stop the local proxy in the window, copy-paste setup, add phone proxies), Download (multi-link downloads with progress) and Settings. Config saves go to the user's own file when the system file is not writable.
- Windows: the downloader no longer needs Unix-only file calls.
- The Python app moved to the `legacy` branch; `main` is Rust only. CI now runs fmt, clippy and tests on Linux, macOS and Windows.

- Rust GUI, second design pass: Inter and Phosphor icons built in, icon sidebar, status always shown as icon plus word, tinted status card, switches, segmented controls (share Off to 5×, IPv6), filled graphs with a legend and hover readout.
- Rust GUI: paper-white light mode and carbon dark mode with paper-white text (Settings → Appearance: Auto, Light, Dark), smaller type and tighter spacing.
- Rust: speed test per connection and all together, with a button that sets shares from the result (`sr speedtest`, Speed test page).
- Rust: Health page and `sr doctor` / `sr report` (checks with a fix for each, support report with addresses masked); Activity page with desktop alerts for drops, returns and cool-downs; first-run welcome card; USB and Bluetooth phones (`usb*`, `rndis*`, `ipheth*`, `bnep*`) are detected as phone links automatically.

## Unreleased

- Security: the route script no longer runs your config file as code. It reads known keys only and checks each value. A linked config file is ignored.
- Security: the phone hook no longer edits a config file that is a link.
- Fix: the phone hook had one person's username built in. Setup now fills in the real user and home folder, for new installs.
- Fix: the phone hook no longer needs `nc`. It checks the phone port with bash.
- Fix: when a desktop banner cannot be shown, the reason goes to the log instead of being hidden. A missing phone address now also raises a banner.
- Fix: route changes replace the old route in one step. A failed change keeps the working route. The phone proxy route has no gap while it is updated.
- Fix: `weights set` with a bad number now explains the problem before asking for a password.
- Fix: route commands time out instead of hanging.
- Security: commands that run as root now use a protected, root-owned copy of the program (`/usr/lib/smart-routing/`) through a fixed helper and a polkit policy. Before, root ran code from your home folder. Run Setup once after updating. Check and repair says when the copy is missing or out of date.
- Fix: `--config` and `--weights` now work after the command name (`smart-routing apply --config FILE`). Before, commands that re-ran themselves with a password prompt failed after the prompt.
- Fix: the permission prompt now says what Smart Routing wants to do, and one approval covers several actions for a few minutes.
- New in `status --json` and `check --json`: `program_files` (`managed`, `missing`, `outdated` or `current`).
- One routing implementation: `smart-routing apply`. The old bash script is now a small shim that calls it (takes effect after Setup runs again). The two copies can no longer drift apart.
- Fix: network events that arrive while a routing run is in progress are no longer dropped. They are folded into one extra run.
- Security: bad values in your phone settings (and a fake `tun2socks` process) can no longer reach a command. They fall back to defaults.
- New: `/run/smart-routing/state.json` and `last_event`, `applied_at` in `status --json`. The phone hook records what happened with `smart-routing event`, so a missed desktop banner no longer hides a problem.
- New background service (`smart-routing.service`, installed and restarted by Setup). It wakes on network changes instead of waiting for NetworkManager, and it never changes routes more than once every 2 seconds. It is sandboxed by systemd. Routes stay in place if it stops.
- New: a connection that is up but has no internet is paused, and comes back by itself. Every 15 seconds the service opens a TCP connection to `1.1.1.1:443` and `8.8.8.8:443` over each connection (no data is sent). Turn it off with `HEALTH_CHECK="off"`, change the addresses with `HEALTH_TARGETS`. See docs/security.md. The last connection is never paused.
- Desktop alerts now come from inside your own session (a user service that watches for phone events), not from root. They work for any user, name the app so your desktop lists it in Notification settings, show each event once, and tell you honestly when Do Not Disturb or a missing alert program hides them. Settings has a switch and a "Send a test alert" button. If the alert service is not set up, the phone hook still sends its own banner.
- Home now shows a phone problem in plain words (for example when the proxy app on the phone did not answer), so a missed alert hides nothing. A paused connection is shown as information, not as a fault.
- Fix: "Detect now" in Settings crashed the app when a phone proxy was running.
- New: `smart-routing report` prints a support summary for bug reports. It hides Wi-Fi names (including ones with apostrophes), hardware addresses, public internet addresses and your user name.
- Project: real kernel tests in private network namespaces (route replace, failed changes, kernel messages, per-connection probes). Lint (ruff, shellcheck), Python 3.14 and the kernel tests run in CI. A release workflow checks the tag, the version and the changelog, then publishes a wheel, a source archive and checksums. The version now lives in one place. Added SECURITY.md, CONTRIBUTING.md, CODE_OF_CONDUCT.md and issue and pull request templates.
- Security: the phone hook no longer edits your config file. It records the phone's address in a root-owned file under `/run`, and the tunnel service reads it after your own settings. Root now never writes into a home folder.
- New: the phone tunnel is checked too. If the proxy app on the phone stops answering, only the tunnel is paused, and it comes back when the app does. The check goes over the real connection to the phone (Wi-Fi or USB cable), never through the tunnel.
- A phone plugged in by USB with its proxy running now has a documented, tested setup next to your own Wi-Fi. Settings says "Proxy network names", since a cable connection name works too.
- Tests: the background service runs for real as root in a private network (it reacts to kernel events, pauses a dead connection, leaves routes when stopped), and the unit files are enabled on a scratch root.
- Wording: the app now says "proxy", not "phone proxy" or "mobile proxy". A proxy can be anywhere: a phone, another computer, or a server. This covers the screens, the setup guide, plain-English results, alerts, the report, the shipped hook and service, the README and the glossary. Commands, flags, `--json` output, config keys and file names are unchanged. A phone stays a named example, and "Phone (USB)" still names a USB device. A test keeps the old wording from coming back.
- Settings: the proxy networks are now picked from a list, not typed. It shows the Wi-Fi and cable networks saved on your computer, connected ones first, and keeps any name already on your list. "Find my proxy" checks the networks you are connected to and ticks the ones where a proxy answers (a plain connection to the gateway, no data sent, in the background). It never turns anything on by itself: you press Save, because a stranger's network could run a proxy and receive all your traffic. A name can still be added by hand for a network that is not saved yet.
- Fix: a USB cable named like `enp5s0f3u1i1` is now shown as "Phone (USB)" on Home, not "Ethernet", so the three rows (Wi-Fi, your cable, and the proxy tunnel) make sense.
- Internal cleanup: one safe file writer and one file installer instead of ten copies; the app reads which connections are paused from data, not from a sentence; the code fingerprint is worked out once, not every 5 seconds; fewer repeated settings reads in the service.
- Developers: `SMART_ROUTING_ALLOW_TREE=1` runs your source folder as root. `scripts/dev-run.sh` sets it.
- Tests: network-free checks for the hook, the config reader, route order and the protected copy.

## 0.2.0 - 2026-11-24

- Home is the main screen. Other pages moved behind "Advanced settings" on Home, with a "Home" button to come back.
- Main switch: "Smart Routing is on/off" on Home, `smart-routing on|off`. Off removes only Smart Routing's route and stays off after a restart.
- Setup guide for new users: five screens, opens by itself on first launch, one password prompt. "No phone proxy" skips the phone files (`setup --no-phone`). Can install tun2socks-bin through paru or yay.
- New install script: private Python environment (Arch blocks `pip install --user`), installs only missing packages, adds a menu entry, opens the app. Safe to run again.
- Phone tunnel files are optional in checks.
- Remove everything: `smart-routing uninstall` and a button in Check and repair. Preview first; deletes Setup's files, removes only Smart Routing's lines from your phone hook, restores your original phone tunnel service, keeps your settings. Each step reports its own failure and the rest still run. `uninstall.sh --all` uses it.

- Share drop-down per connection on Home, and "Use these speeds as shares" after a speed test. `smart-routing shares NAME=N ...` sets several with one password prompt.
- Live traffic per connection on Home, and data used per connection on Details.
- Details page rebuilt: plain summary, readable connection table, system checklist, phone tunnel controls only when a phone proxy is used, raw routes behind a toggle.
- Check and repair shows a checklist, problems first. Activity shows one plain line per routing run.
- Tabs renamed: Home, Details, Settings, Check and repair, Activity. Health "Off" renamed "Not sharing".
- Fix: a tunnel with no known proxy no longer joins sharing.
- Fix: reading a connection's gateway skips Smart Routing's own shared route. Before, re-applying with two physical connections failed with "invalid gateway".

- Speed test and connection test: "Test speed" on Home, `smart-routing speedtest`. Per connection and all together. Runs in the background.
- Switch any connection on or off from Home (`smart-routing switch`). Stored as a share of 0.
- The phone proxy is optional. New `PROXY_MODE` (auto, manual, off). The proxy address is found from the running `tun2socks`. `tun2socks` and `nmcli` are optional software.
- More adapter names are detected (`ens`, `eth`, `wlp`, `wwan`).
- Phone settings are saved without a password and keep extra keys.
- The routing script follows the same rules. It takes effect after Setup runs again.

- New Home screen: one plain health sentence, a list of connections with readable names, one main button.
- Old tabs moved under Advanced with plain labels.
- Setup, check and verify show plain sentences in the GUI instead of JSON.
- IPv6 bypass warning on Home, with a one-click fix and `smart-routing ipv6 check|fix`.
- Shares are edited with one number box per connection.
- "Preview apply" button. Paths no longer assume one user's home folder.
- README rewritten for everyday users. Added CONTEXT.md (glossary), AGENTS.md and docs/requirements.md.

## 0.1.0 - 2026-11-22

- Initial open-source release.
- Dynamic multi-WAN multipath routing controller.
- Pixel 8 tun2socks loop prevention and proxy auto-detect integration.
- NetworkManager dispatcher and systemd integration assets.
- PyQt6 GUI dashboard/setup/config/logs.
- CLI for status/check/setup/apply/verify/weights/service/logs.
- Arch/CachyOS bootstrap install script.
