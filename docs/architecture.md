# Architecture

## Components

### Routing controller
- Code: `smart-routing apply` (`routing.py` applies, `discovery.py` decides). This is the only copy of the routing rules.
- Installed shim: `/usr/local/bin/smart-multipath.sh`. It only calls `smart-routing apply` and always exits 0, so old hooks and the tun2socks service keep working. Source: `src/smart_routing/resources/smart-multipath.sh`.
- Responsibilities:
  - read the proxy settings as checked data (bad values fall back to defaults)
  - discover active candidate interfaces and gateways
  - detect tun2socks proxy underlying interface
  - pin `${PROXY_IP}/32` metric 5 when tun is up
  - build metric 10 multipath/single default route, replacing the old route in one step
  - log via `logger -t smart-multipath`
- Bursts of network events are folded together. A caller first marks "work pending" (`/run/smart-multipath.dirty`), then tries the lock (`/run/smart-multipath.lock`). The run that holds the lock checks the mark after it unlocks and goes around again, up to 5 rounds.

### Background service
- `smart-routing daemon`, run by `smart-routing.service` (installed by Setup, runs as root, sandboxed by systemd). Optional: the NetworkManager hooks still work without it.
- Wakes on kernel network changes (`netlink.py`, standard library only), waits 1 second for a burst to settle, then runs `apply`. Never changes routes more than once every 2 seconds. Re-applies every 5 minutes in case a route was removed.
- Health checks (`health.py`): every 15 seconds, a TCP connect to `HEALTH_TARGETS` over each connection on its own. 3 failures in a row pause a connection, 2 good tries bring it back. The last connection is never paused, and if every connection fails at once nothing is paused. The phone tunnel is not checked.
- The pause list goes in the state file with a time stamp. `apply` leaves paused connections out. A pause older than 2 minutes is ignored, so a dead service cannot leave a connection paused.
- If the service stops, routes stay in place. systemd restarts it, and a watchdog restarts it if it hangs.
- It serves one owner: the person who ran Setup (`SMART_ROUTING_HOME` in the unit). Run Setup again after moving a home folder.

### Desktop alerts
- The proxy hook records an event (`smart-routing event`), which also replaces `/run/smart-routing/last-event`. A user-level systemd path unit (`smart-routing-notify.path`, installed in `/usr/lib/systemd/user/` and enabled for everyone by Setup) watches that marker and runs `smart-routing notify` as the user.
- `notify.py` sends the banner from inside the user's session with the standard `org.freedesktop.Notifications` service, through `busctl`. No extra software, no root-to-user hop, no hardcoded user. The banner names the app with the `smart-routing` desktop entry, so the desktop lists it under Notification settings.
- Each event is shown once (the last time shown is kept in the user's state folder). Do Not Disturb is read where the desktop exposes it: the standard `Inhibited` property (KDE and others), or GNOME's `show-banners` setting (only trusted on GNOME). Otherwise it is "unknown".
- A banner is a bonus. Home always shows problem events (`last_event`), so nothing depends on a banner being seen. If the alert service is not set up, the hook still sends its own banner as a fallback.
- Settings: `DESKTOP_ALERTS` (on or off) and a "Send a test alert" button that reports honestly (shown, hidden by Do Not Disturb, no alert program, or refused).

### State file
- `/run/smart-routing/state.json`, written by root, readable by everyone. Holds the last routing run (`applied_at`, `apply`), the last proxy event (`last_event`) and the paused connections (`health`). Updates are serialized with a lock. Empty after a restart.
- The proxy hook records events with `smart-routing event NAME [DETAIL]` (root only). `status --json` shows them as `last_event` and `applied_at`.

### Protected copy and helper
- Privileged commands run a root-owned copy of the code in `/usr/lib/smart-routing/`, through `/usr/libexec/smart-routing/helper`. A polkit policy names the helper. See `program_files.py` and `docs/security.md`.

### CLI
- `smart_routing.cli` (`smart-routing` command)
- Status/check/apply/verify/setup/weights/service/logs
- Privileged operations can self-elevate through `pkexec` for specific commands.

### GUI
- `smart_routing_gui.app` (`smart-routing-gui`)
- PyQt6 dashboard, setup wizard, config/weights editor, logs/diagnostics export.
- Calls CLI commands; uses `pkexec` for privileged mutations.

### System integration
- sysctl: `/etc/sysctl.d/99-multipath.conf`
- NM dispatcher: `/etc/NetworkManager/dispatcher.d/90-smart-multipath`
- Proxy auto-detect dispatcher: `/etc/NetworkManager/dispatcher.d/99-tun2socks` (patched, preserved)
- tun2socks service: `/etc/systemd/system/tun2socks.service` (patched, preserved)

## Routing decision

Candidate uplinks: any active Ethernet, USB, Bluetooth, Wi-Fi or mobile broadband adapter with IPv4 and its own default gateway. That includes a second Wi-Fi (built-in or USB) together with a cable. Docker, bridges and VPNs are not candidates.

The connection that reaches the proxy is chosen automatically: the adapter you picked, else the one whose address range contains the proxy, else a known proxy network name, else the only connected Wi-Fi. Several Wi-Fi connections are never guessed between. `PROXY_WIFI=auto` is the default.

- If `tun0` UP:
  - `PROXY_IP/32` -> underlying physical iface/gateway, metric 5.
  - underlying iface excluded from multipath pool.
  - `tun0` included as nexthop with configured weight.
- If `tun0` DOWN:
  - remove stale `PROXY_IP/32`.
  - `wlan0` can be included as normal uplink.

Multipath default:
- >=2 uplinks: `ip route replace default metric 10 nexthop ...`
- 1 uplink: `ip route replace default metric 10 via ... dev ...` or `dev tun0`
- 0 uplinks: no managed metric 10 default.

## Config

- tun2socks config: `~/.config/tun2socks/config.env`
- Known proxy networks: `~/.config/tun2socks/whitelist.txt`
- weights: `/etc/smart-multipath.weights`

## Safety

- idempotent setup
- timestamped backups
- atomic writes
- no password/account modification
- pkexec for privileged actions
