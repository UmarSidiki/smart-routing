# Architecture

## Components

### Routing controller
- Installed asset: `/usr/local/bin/smart-multipath.sh`
- Source template: `src/smart_routing/resources/smart-multipath.sh`
- Responsibilities:
  - read tun2socks config
  - discover active candidate interfaces and gateways
  - detect tun2socks proxy underlying interface
  - pin `${PROXY_IP}/32` metric 5 when tun is up
  - build metric 10 multipath/single default route
  - log via `logger -t smart-multipath`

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
- Pixel auto-detect dispatcher: `/etc/NetworkManager/dispatcher.d/99-tun2socks` (patched, preserved)
- tun2socks service: `/etc/systemd/system/tun2socks.service` (patched, preserved)

## Routing decision

Candidate uplinks: active `eno*`, `enp*`, `usb*`, `wlan*` with IPv4 and default gateway.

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
- Pixel whitelist: `~/.config/tun2socks/whitelist.txt`
- weights: `/etc/smart-multipath.weights`

## Safety

- idempotent setup
- timestamped backups
- atomic writes
- no password/account modification
- pkexec for privileged actions
