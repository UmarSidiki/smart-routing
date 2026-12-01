# Requirements

Words in **bold** are defined in [CONTEXT.md](../CONTEXT.md).

## Background

People often have more than one way to get online. A laptop may have Ethernet, Wi-Fi, a phone plugged in by USB, and a proxy (for example a phone that shares its mobile data through a proxy app). Linux normally uses only one of them at a time.

What the project set out to do:

1. Combine these connections for more total speed, without a VPN service and without a data cap.
2. Make it automatic. Plug in a phone or cable, and it adapts.
3. Never hardcode adapter names or gateways. Android and other systems change them.
4. Let people favour a faster connection (shares).

What we learned along the way:

- One connection to a server uses one path. Only parallel activity is combined. For one big file the advice is a multi-connection downloader (`aria2c -x 16 -s 16`, qBittorrent, Motrix, JDownloader). Some file hosts reject many connections from two public addresses, so lower `-x` to 4 if you get a 403 or 429.
- The proxy address must be pinned to the connection that reaches it, or the tunnel loops.
- That connection is left out of the shared set while the tunnel is up.
- `rp_filter=2` and `fib_multipath_hash_policy=1` are needed.
- **IPv6 can bypass the tunnel.** A connection with a public IPv6 address lets sites that prefer IPv6 go around an IPv4 tunnel. The app detects this and can turn IPv6 off for that connection.

## What the app is for

Use more than one internet **connection** at the same time on a Linux computer, mainly: Ethernet, Wi-Fi, a phone plugged in by USB, and a **Proxy** reached through a **Proxy tunnel**. Together they give more total speed, and if one drops the others carry on.

## Who uses it

- **Everyday user.** Has two or more connections. Wants them combined and wants to know it is working. Does not know what a route, metric or nexthop is.
- **Power user.** Wants to set **shares**, edit proxy settings, read logs, export diagnostics, script the CLI.

## Design goals

The first version was built for power users only. These goals came from reviewing it, and every requirement below traces back to one:

1. **Plain first screen.** Say whether it works, in words. No jargon.
2. **One obvious next step.** Each screen has one main action.
3. **Guided first run.** Setup is a short guide, not five buttons and raw JSON.
4. **No hardcoded paths or names.** Settings live in the running user's own home folder.
5. **Errors in plain words,** with raw output only behind a toggle.
6. **The proxy is optional,** and can be anywhere.

## Requirements

Priority: **M** must, **S** should, **C** could.

### Understanding

| ID | Requirement | Priority |
|---|---|---|
| U1 | The README starts with one plain sentence on what the app does and one on who it is for, before any command. | M |
| U2 | The README explains **flows** in plain words, so nobody expects one download to get faster. | M |
| U3 | Every screen uses the words in CONTEXT.md. Jargon words (route, metric, nexthop, rp_filter, gateway) appear only under Advanced. | M |
| U4 | The proxy setup is documented as optional, and as working with a proxy anywhere (a phone, another computer, a server). | M |
| U5 | The app tells users how to speed up one big download: use a multi-connection downloader such as `aria2c`, qBittorrent or Motrix. | M |

### First run

| ID | Requirement | Priority |
|---|---|---|
| F1 | If the app is not set up, the home screen shows one button: "Set up Smart Routing". | M |
| F2 | Setup shows plain progress and a plain result ("Done" or "This failed, and here is why"). | M |
| F3 | Setup never needs the user to read JSON. | M |
| F4 | Config files live in the running user's own home folder, never a fixed path. | S |

### Everyday use

| ID | Requirement | Priority |
|---|---|---|
| E1 | The home screen shows one **Health** sentence in large type: Working, Needs attention or Off. | M |
| E2 | Below it, a short list of the user's **connections**, each with a name a person can read ("Ethernet", "Wi-Fi", "Phone (USB)", "Proxy tunnel"), a status, and whether it is in the **Pool**. | M |
| E3 | One main button changes with the state: "Set up", "Fix it" or "Turn on". Only one is shown at a time. | M |
| E4 | When a connection is left out of the Pool, the screen says why in one line ("Used to reach your proxy"). | S |
| E5 | The screen refreshes by itself every few seconds. | M |
| E6 | If the proxy tunnel is on and the connection that reaches the proxy has a public IPv6 address, show a warning: "Some sites may skip your proxy." Offer a one-click fix that turns IPv6 off for that Wi-Fi profile. | S |
| E7 | Plugging in or removing a connection updates the Pool with no user action. Met by the NetworkManager hook, which reruns routing on every network change. The Home screen picks the change up within 5 seconds. | M |

### Advanced use

| ID | Requirement | Priority |
|---|---|---|
| A1 | The old tabs stay, grouped under an Advanced section, with plain labels: Connections and Shares, Proxy settings, Logs, Check and repair. | M |
| A2 | **Weights** are edited with a number box per connection, not a text file. | S |
| A3 | The CLI keeps every current command and output. | M |
| A4 | Export Diagnostics stays. | M |

### Safety

| ID | Requirement | Priority |
|---|---|---|
| S1 | Anything that changes the system asks for the user's password through the system prompt. The app never stores it. | M |
| S2 | Setup and Apply can be run repeatedly and give the same result. | M |
| S3 | Files the app replaces are backed up first. | M |
| S4 | A "Preview" is available for Setup and Apply, and changes nothing. | S |

### Testing

| ID | Requirement | Priority |
|---|---|---|
| T1 | One button tests the speed of each connection and shows it next to that connection. | M |
| T2 | The test also shows the speed of all connections together, and says how it compares with the single connections added up. | M |
| T3 | A connection that is slow or not answering is called out in plain words, with the suggestion to switch it off. | S |
| T4 | The test runs in the background, so the window never freezes. The test address can be changed in Settings. | M |

### Works with or without a proxy

| ID | Requirement | Priority |
|---|---|---|
| P1 | Everything works with no proxy at all. Missing `tun2socks` is never reported as a problem. | M |
| P2 | Proxy mode: Automatic (find it if one is running), Manual (use typed values), Off (ignore it). | M |
| P3 | In Automatic mode, the proxy address is read from the running `tun2socks`. A "Detect now" button fills in the fields. | S |

### Manual control

| ID | Requirement | Priority |
|---|---|---|
| M1 | Each connection has a tick box on Home to switch it on or off, with one password prompt. | M |
| M2 | Adapter names are detected automatically (wired, USB, Wi-Fi, mobile broadband). Docker, bridges and VPNs are never treated as connections. | M |
| M3 | Settings in your own home folder are saved without asking for a password, and keep any extra keys you added. | S |
| M4 | Shares can be changed from Home, and set from the speed test in one step. | M |
| V1 | Live traffic per connection, and data used per connection. | S |
| V2 | Details, Check and repair, and Activity read as plain English. Raw output only behind a toggle. | M |

## Not in scope

- Combining one single connection across several uplinks. It needs a relay server, which is how bonding services work, and the project avoids that.
- A built-in download manager. The app only recommends one.
- Upload speed tests.
- Adding an adapter with an unusual name by hand. Wired, USB, Wi-Fi and mobile broadband names are detected on their own.
- Windows and macOS.
- IPv6 routing.

## Success check

A person who has never used the app opens it, and within ten seconds can say whether it is working and which connections it is using, without reading a manual.

## Status

| ID | State |
|---|---|
| U1 to U5, F1 to F4, E1 to E7, A1 to A4, S1 to S4 | Done. See earlier notes in CHANGELOG. |
| T1, T2, T4 | Done. "Test speed" on Home, in the background. CLI: `smart-routing speedtest`. |
| T3 | Done. Home names slow connections and suggests switching them off. |
| P1 | Done. Optional software is reported as optional. A computer with no proxy plans and verifies cleanly. |
| P2, P3 | Done. `PROXY_MODE` in `config.env`, a mode choice in Settings, `smart-routing proxy detect`. |
| M1 | Done. Tick box per connection. CLI: `smart-routing switch NAME on\|off`. |
| M2 | Done. Adapter patterns widened to `eno`, `enp`, `ens`, `eth`, `usb`, `wlan`, `wlp`, `wwan`. |
| M3 | Done. |
| M4 | Done. Share drop-down per connection on Home; "Use these speeds as shares" after a test. |
| V1 | Done. Live traffic per connection (Home) and data used since the app opened (Details). |
| V2 | Done. Details, Check and repair, and Activity rebuilt in plain English. |
| H1 | Done. Home is the main screen; Advanced settings open from a menu on Home. |
| P4 | Done. Main switch on Home and `smart-routing on` and `off`. Health "Turned off" vs "Not sharing". |
| W1 | Done. Setup guide (five screens), opens on first launch, "No proxy" skips the proxy files. |
| I1 | Done. `scripts/install.sh` works on current Arch (private environment), safe to run again. |
| R1 | Done. Remove everything (`smart-routing uninstall`, button in Check and repair), with preview. |

## Later additions

| ID | State |
|---|---|
| H1 | Done. A background service keeps routes right and pauses a connection that has no internet, then brings it back. Off switch: `HEALTH_CHECK="off"`. |
| H2 | Done. The proxy tunnel is checked through the proxy's own address, never through the tunnel. |
| N1 | Done. Proxy events (connected, not found) are shown on Home, and sent as a desktop alert from the user's own session. |
| N2 | Done. Proxy networks are picked from a list, and "Find my proxy" ticks the ones where a proxy answers. Nothing is trusted automatically. |
| X1 | Done. Commands that run with full permission use a protected, root-owned copy of the program. |
| X2 | Done. `smart-routing report` prints a support summary with private details hidden. |
| X3 | Done. The window can be resized freely, and every Advanced page scrolls. |
| UX | Planned. See [design/2026-12-01-ux-overhaul-design.md](design/2026-12-01-ux-overhaul-design.md). |

## Verification

- The test suite covers the speed test against a local server, the proxy modes, switched-off connections, detection, the settings files, the GUI (offscreen), the background service, and the alert logic. Nothing uses the internet.
- Real kernel behavior is tested in private network namespaces (no root, never touching the host): route replacement, failed changes, kernel messages, per-connection probes, and the background service reacting to a lost connection and pausing a dead one.
- Tests are isolated from the machine they run on, so they behave the same whether or not Smart Routing is installed there.
- CI runs lint (ruff, shellcheck), the tests on Python 3.10 to 3.14, and the kernel tests.

Not verified automatically: desktop alerts on GNOME (only KDE was checked on real hardware), and the password prompt screens.
