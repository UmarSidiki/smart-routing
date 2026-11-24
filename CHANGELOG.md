# Changelog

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
