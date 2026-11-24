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

## tun2socks loops / no internet on Pixel hotspot

Symptom: traffic loops or fails when Pixel hotspot is active.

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

## pkexec/auth issues

GUI/CLI privileged actions use `pkexec`. If polkit auth fails or is locked out, resolve the system auth issue first; Smart Routing does not store passwords and does not modify account passwords.

## USB tether interface name changes

Expected. The controller discovers `enp*`/`usb*` dynamically by live interface and gateway; no static interface name config is required.
