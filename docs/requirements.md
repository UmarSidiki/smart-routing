# Requirements

Words in **bold** are defined in [CONTEXT.md](../CONTEXT.md).

## Where this came from

The project started from a Gemini chat called "Combining Dual Phone Connections on Linux". The owner pasted it in. The facts below come from it.

**The owner's setup (CachyOS laptop):**
- Pixel 8 on unlimited mobile data. It only works through a proxy app (Easy Proxy). The laptop joins its Wi-Fi hotspot (`wlan0`), and `tun2socks` turns that proxy into a tunnel (`tun0`). An existing script detects the proxy address when the laptop joins a known hotspot name.
- Pixel 6 Pro, plugged in by USB, acting as a network adapter (`enp5s0f3u1`). It passes along a home Wi-Fi connection.
- Ethernet (`eno1`), sometimes.

**The owner's goals:**
1. Combine these connections for more total speed, without a VPN and without Speedify's 5 GB cap.
2. Make it automatic. Plug in a phone or cable, and it adapts. Keep using the proxy when the Pixel 8 connects.
3. Never hardcode interface names or gateways. Android changes them.
4. Let the user favour a faster connection (weights).

**What the chat established:**
- One connection to a server uses one path. Only parallel activity is combined. The chat's advice for one big file is a multi-connection downloader (`aria2c -x 16 -s 16`, qBittorrent, Motrix, JDownloader). Some file hosts reject many connections from two public addresses, so lower `-x` to 4 if you get a 403 or 429.
- The proxy address must be pinned to the hotspot Wi-Fi, or the tunnel loops.
- The hotspot Wi-Fi is left out of the shared set while the tunnel is up.
- `rp_filter=2` and `fib_multipath_hash_policy=1` are needed.
- **IPv6 can bypass the tunnel.** The hotspot Wi-Fi had a public IPv6 address. Sites that prefer IPv6 can go around the IPv4 tunnel. The chat's fix is to disable IPv6 on the hotspot profile. The app does not detect or fix this today.
- Weights can also be tested with a temporary variable (`WEIGHT_TUN0=2`), but the weights file is the lasting way.

## What the app is for

Use more than one internet **connection** at the same time on a Linux computer, mainly: Ethernet, Wi-Fi, a phone plugged in by USB, and a **Proxy phone** reached through a **Phone tunnel**. Together they give more total speed, and if one drops the others carry on.

## Who uses it

- **Everyday user.** Has two or more connections. Wants them combined and wants to know it is working. Does not know what a route, metric or nexthop is.
- **Power user.** Wants to set **weights**, edit proxy settings, read logs, export diagnostics, script the CLI.

## What is wrong today

I read the GUI (`src/smart_routing_gui/app.py`) and the README. The app is built for the Power user only.

1. **The first screen shows jargon.** The Dashboard shows "rp_filter/hash", "hash policy", "Proxy route" and a table headed Interface, Gateway, Role. None of it says whether things are working.
2. **There is no plain answer.** Nothing says "Working" or "Not working". The user has to read route lines.
3. **Four tabs, no order.** Dashboard, Setup / Repair, Config / Weights and Logs / Diagnostics. A new user does not know which to open first.
4. **Button labels are internal terms.** "Apply Multipath (root)", "Run Setup + Install Deps (root)", "Setup Dry Run".
5. **Setup is not guided.** First-time setup is five buttons in a row, and the result is raw JSON.
6. **The README opens with technical terms.** "Dynamic multi-WAN per-connection load balancing" and "nexthop multipath" come before any plain description.
7. **The phone is assumed.** Most readers have no Proxy phone. The README treats it as the main case.
8. **Hardcoded paths.** `/home/umar/...` appears in the code, GUI, docs and install steps. Another user cannot run it as is.
9. **Errors are raw.** Failures show command output in a dialog.

## Requirements

Priority: **M** must, **S** should, **C** could.

### Understanding

| ID | Requirement | Priority |
|---|---|---|
| U1 | The README starts with one plain sentence on what the app does and one on who it is for, before any command. | M |
| U2 | The README explains **flows** in plain words, so nobody expects one download to get faster. | M |
| U3 | Every screen uses the words in CONTEXT.md. Jargon words (route, metric, nexthop, rp_filter, gateway) appear only under Advanced. | M |
| U4 | The phone setup is documented as optional. | M |
| U5 | The app tells users how to speed up one big download: use a multi-connection downloader such as `aria2c`, qBittorrent or Motrix. | M |

### First run

| ID | Requirement | Priority |
|---|---|---|
| F1 | If the app is not set up, the home screen shows one button: "Set up Smart Routing". | M |
| F2 | Setup shows plain progress and a plain result ("Done" or "This failed, and here is why"). | M |
| F3 | Setup never needs the user to read JSON. | M |
| F4 | Config files live in the running user's own home folder, not a fixed `/home/umar` path. | S |

### Everyday use

| ID | Requirement | Priority |
|---|---|---|
| E1 | The home screen shows one **Health** sentence in large type: Working, Needs attention or Off. | M |
| E2 | Below it, a short list of the user's **connections**, each with a name a person can read ("Ethernet", "Wi-Fi", "Phone (USB)", "Phone tunnel"), a status, and whether it is in the **Pool**. | M |
| E3 | One main button changes with the state: "Set up", "Fix it" or "Turn on". Only one is shown at a time. | M |
| E4 | When a connection is left out of the Pool, the screen says why in one line ("Used to reach your phone"). | S |
| E5 | The screen refreshes by itself every few seconds. | M |
| E6 | If the phone tunnel is on and the hotspot Wi-Fi has a public IPv6 address, show a warning: "Some sites may skip your phone connection." Offer a one-click fix that turns IPv6 off for that Wi-Fi profile. | S |
| E7 | Plugging in or removing a connection updates the Pool with no user action. Met by the NetworkManager hook, which reruns routing on every network change. The Home screen picks the change up within 5 seconds. | M |

### Advanced use

| ID | Requirement | Priority |
|---|---|---|
| A1 | The old tabs stay, grouped under an Advanced section, with plain labels: Connections and Shares, Phone settings, Logs, Check and repair. | M |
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

### Works with or without a phone proxy

| ID | Requirement | Priority |
|---|---|---|
| P1 | Everything works with no phone proxy at all. Missing `tun2socks` is never reported as a problem. | M |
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

- Combining one single connection across several uplinks. It needs a relay server, which is how Speedify works and what the owner wants to avoid.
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
| P1 | Done. Optional software is reported as optional. A computer with no phone proxy plans and verifies cleanly. |
| P2, P3 | Done. `PROXY_MODE` in `config.env`, a mode choice in Settings, `smart-routing proxy detect`. |
| M1 | Done. Tick box per connection. CLI: `smart-routing switch NAME on\|off`. |
| M2 | Done. Adapter patterns widened to `eno`, `enp`, `ens`, `eth`, `usb`, `wlan`, `wlp`, `wwan`. |
| M3 | Done. |
| M4 | Done. Share drop-down per connection on Home; "Use these speeds as shares" after a test. |
| V1 | Done. Live traffic per connection (Home) and data used since the app opened (Details). |
| V2 | Done. Details, Check and repair, and Activity rebuilt in plain English. |
| H1 | Done. Home is the main screen; Advanced settings open from a menu on Home. |
| P4 | Done. Main switch on Home and `smart-routing on` and `off`. Health "Turned off" vs "Not sharing". |
| W1 | Done. Setup guide (five screens), opens on first launch, "No phone proxy" skips phone files. |
| I1 | Done. `scripts/install.sh` works on current Arch (private environment), safe to run again. |
| R1 | Done. Remove everything (`smart-routing uninstall`, button in Check and repair), with preview. |

**How it was checked.**
- 80 tests pass. They cover the speed test against a local server (including a socket tied to one adapter), the proxy modes, switched-off connections, detection, the settings file and the GUI.
- On the real machine: `proxy detect`, `speedtest` (single, combined, quick and full) and the GUI's Test speed button. The GUI ran as a real Wayland window.
- Real result on this machine: the USB phone gave about 8 Mbps and the phone tunnel about 0.2 Mbps, with a 2 second delay. Together they reached about 19 Mbps.

**Not checked.**
- The updated routing script (`smart-multipath.sh`) passes `bash -n` and its address-reading line was tried on a sample, but it was not run against live routes. The installed copy changes only when Setup runs again.
- The manual controls were run end to end on a real Linux kernel inside a private network sandbox (`unshare -rnm`) with three fake connections. Your real routes were not touched. Checked there: apply, a share change from the drop-down (3×), "Use these speeds as shares" (5×, 2×, 1× in one command), switching a connection off and on, unplugging a connection, and refusing bad input. The installed routing script was run the same way, twice, with a stray `tun0` present: it kept the switched-off connection out, applied the shares, ignored the tunnel, and gave the same result both times.
- That sandbox found a bug, now fixed: after the first apply, the Python code could read another connection's gateway from Smart Routing's own shared route, so every later apply, share change or switch failed with "invalid gateway" whenever two physical connections were shared. Your machine was not affected only because its second connection is the phone tunnel, which has no gateway.
- Main switch: run on a real kernel in the network sandbox through the CLI and the installed script. Off removed only Smart Routing's route and kept normal routes; on restored sharing; a network change while off left everything alone.
- Setup guide: every screen shown on the fresh-computer sandbox, where it opened by itself. "Set up now" was not pressed, because it opens a real password prompt; its success and failure paths are covered by tests.
- Install script: run for a brand-new user (separate home folder) and run again. The app's commands and GUI loaded, and a command run with root's clean environment found the app.
- Remove everything: previewed on the real machine (changes nothing), then run for real in a sandbox where the system folders were copies of the real ones. Every Smart Routing file was removed, the phone hook kept with only its 3 added lines removed (still a valid script), the original phone tunnel service restored from its backup, and a second run had nothing left to do. The preview caught a bug first: it would have deleted the phone hook, because the bundled copy matches it. It now never deletes that file.
- Not pressed on your real machine: the buttons that ask for a password. Set up, Turn on and Fix it have not run outside tests.
- A fresh computer was simulated, not used. A sandbox (`bwrap`) hid `tun2socks`, every installed Smart Routing file and the home folder, with its own process list. Nothing on the real system changed. In it: `check` reports no problem, the setup preview lists `tun2socks` as optional, `proxy detect` finds nothing, the planner shares Wi-Fi and USB, and Home shows "Not set up yet" with only the setup button. The real network adapters were still visible, so a computer with different hardware was not simulated.
- The sandbox found a bug, now fixed: in Automatic mode a tunnel with no known proxy joined sharing with no loop protection. The tunnel is now used only when its proxy address is known.
