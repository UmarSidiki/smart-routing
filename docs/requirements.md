# Requirements

What Smart Routing must do, and whether it does. "Tested" means unit or integration tests; "run" means exercised on real hardware.

## Must do

| # | Requirement | State |
|---|---|---|
| 1 | Use several connections at once and survive one dropping | Linux: done, tested and run. macOS/Windows: via the proxy, compiles, **not run** |
| 2 | Work on any Linux distribution with only `ip` installed | done; installer names the package for apt, dnf, zypper, apk, pacman |
| 3 | No VPN, account, relay or telemetry | done |
| 4 | Detect connections automatically, including USB/Bluetooth phones | done, tested |
| 5 | Pause a connection with no internet and bring it back | done, tested (probes 15 s up, 4 s down) |
| 6 | Shares (Off, 1× to 5×), speed caps, auto weights | done, tested |
| 7 | Speed test per link and combined; set shares from it | done; logic tested, **not run against the live internet in CI** |
| 8 | A single large download uses every link | done (`sr download` on the command line; the window has no Download page), tested |
| 9 | Local SOCKS5 and HTTP CONNECT proxy, no root | done, tested end to end on loopback |
| 10 | Phone as a proxy link, with cool-down | done, tested |
| 11 | Game mode (UDP stays on one link) | done, tested |
| 12 | Health checks and a masked support report | done, tested |
| 13 | Alerts and an activity list | done; alerts on Linux and macOS only |
| 14 | A professional window: light and dark, plain words, status never by color alone | done; checked by screenshots on Linux |
| 15 | Windows and macOS | compiles in CI; **not run on real machines** |

## Quality bar

- `cargo fmt`, `cargo clippy -D warnings` and `cargo test` pass on Linux, macOS and Windows in CI.
- `unsafe` is forbidden.
- Pure logic is tested without a network or real clock.

## Not done

- Windows: the downloader cannot yet bind to an adapter (`reqwest` `.interface()` is Unix only); notifications.
- Distro packages and signed macOS/Windows builds ([Packaging](packaging.md)).
- Hardening options for the systemd unit.
- Translations.
