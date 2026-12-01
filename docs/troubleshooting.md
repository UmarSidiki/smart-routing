# Troubleshooting

## Check status

```bash
smart-routing status
smart-routing check
smart-routing verify
ip -4 route show default
ip -4 route get <PROXY_IP>
```

## Logs

```bash
smart-routing logs -n 120
journalctl -t smart-multipath -n 100 --no-pager
journalctl -t tun2socks-automator -n 100 --no-pager
journalctl -u tun2socks.service -n 100 --no-pager
```

## tun2socks loops / no internet over a proxy

Symptom: traffic loops or fails when a proxy (for example a phone hotspot) is active.

Checks:
- `tun0` should be UP.
- `ip route get $PROXY_IP` must go through the underlying physical interface (usually `wlan0`), not `tun0`.
- `${PROXY_IP}/32` should exist at metric 5.

Fix:
```bash
sudo smart-routing apply
sudo systemctl restart tun2socks.service
```

## Only one uplink active

This is expected: Smart Routing installs a single metric 10 default route. Multipath nexthops appear only when 2+ uplinks are active.

## Single download not using all links

Linux multipath nexthops distribute **flows/connections**, not packets. Use multi-connection downloads/apps to observe aggregate throughput.

## Stale routes

```bash
sudo smart-routing apply
ip -4 route show default
```

The controller clears managed metric 10 defaults before applying current plan.

## "Smart Routing needs to install its system files first"

Open Check and repair and choose Set up. Setup puts a protected copy of the program in `/usr/lib/smart-routing/`. After you update the app, Check and repair says the copy is out of date. Run Setup again to refresh it.

## I did not see an alert

Alerts are a bonus. Open Smart Routing: Home always shows a proxy problem in words. To check alerts, open Settings and press "Send a test alert". It tells you what it found: sent, hidden by Do Not Disturb, or no alert program running (some minimal desktops, such as a bare sway or i3 setup, need one like `mako`, `dunst` or `swaync`). Alerts start at your next login if Setup could not reach your session. Turn them off with "Show a desktop alert..." in Settings.

## A connection is paused

If a connection has no internet, the background service pauses it so no traffic is sent into the void. It comes back by itself after two good checks. See why with `smart-routing status --json` (`plan.unhealthy`) and `smart-routing logs`. To stop pausing, set `HEALTH_CHECK="off"` in `~/.config/tun2socks/config.env`. Check the service with `systemctl status smart-routing.service`.

## pkexec/auth issues

GUI/CLI privileged actions use `pkexec`. If polkit auth fails or is locked out, resolve the system auth issue first; Smart Routing does not store passwords and does not modify account passwords.

## USB tether interface name changes

Expected. The controller discovers `enp*`/`usb*` dynamically by live interface and gateway; no static interface name config is required.
