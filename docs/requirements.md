# Requirements

What Smart Routing must do, and whether it does. "Tested" means unit or integration tests; "run" means exercised on real hardware.

## Must do

| # | Requirement | State |
|---|---|---|
| 1 | Use several connections at once and survive one dropping | Linux: done, tested and run. macOS/Windows: via the proxy, compiles, **not run** |
| 2 | Work on any Linux distribution with only `ip` installed | done; installer names the package for apt, dnf, zypper, apk, pacman |
| 3 | No outside server, account, relay or telemetry (VPN mode is local) | done |
| 4 | Detect connections automatically, including USB/Bluetooth phones | done, tested |
| 5 | Pause a connection with no internet and bring it back | done, tested (probes 15 s up, 4 s down) |
| 6 | Shares (Off, 1× to 5×), speed caps, auto weights | done, tested |
| 7 | Speed test per link and combined; set shares from it | done; run on hardware against Cloudflare |
| 8 | A single large download uses every link | done (`sr download` on the command line; the window has no Download page), tested |
| 9 | Local SOCKS5 and HTTP CONNECT proxy, no root | done, tested end to end on loopback |
| 10 | Phone as a proxy link, with cool-down | done, tested |
| 11 | Game mode: new flows avoid a link carrying a game or call (VPN mode; DNS, NTP, QUIC and mDNS do not count) | done, tested |
| 12 | Health checks and a masked support report | done, tested |
| 13 | Alerts and an activity list | done; alerts on Linux and macOS only |
| 14 | A professional window: light and dark, plain words, status never by color alone | done; contrast test in CI, old screenshots |
| 15 | Windows and macOS | compiles in CI; **not run on real machines** |
| 16 | One engine in the service; window and `sr` are clients | done, tested over a temp socket |
| 17 | VPN mode: every app through a local adapter, TCP and UDP, no server | done, unit tested; **not yet run on real hardware** |
| 18 | Route mode balances IPv6, sets multipath hashing and `rp_filter`, restores them on stop | done, command tests |
| 19 | Phone proxies follow trusted networks; the network is kept for the proxy; remote DNS; the proxy hop is pinned to its adapter | done, tested and run with a USB-tethered phone |
| 20 | App rules: connections, backup and per-app cap | done; app lookup parsers tested, end-to-end not run |
| 23 | Health fixes every fixable problem and explains the rest | done, tested; GUI button not exercised with root here |
| 21 | Names, colours and data allowances per network | done, calendar and scheduler tested |
| 22 | `sr cleanup` and `ExecStopPost` restore normal routing | done, command tests |

## Quality bar

- `cargo fmt`, `cargo clippy -D warnings` and `cargo test` pass on Linux, macOS and Windows in CI.
- `unsafe` is forbidden.
- Pure logic is tested without a network or real clock.

## Not done

- VPN mode and app rules have not been exercised on real hardware; kernel tests in private network
  namespaces are still to be added.
- A phone proxy in **route mode** does not yet get its own `srp0` adapter; use VPN mode or the
  local proxy there.
- New screenshots and the `--demo`/`--screenshot` modes; the current images predate Apps and the
  connection editor.
- Windows: the downloader cannot yet bind to an adapter (`reqwest` `.interface()` is Unix only);
  notifications.
- Distro packages and signed macOS/Windows builds ([Packaging](packaging.md)).
- Translations.
