# Security

## Privilege model

- Status/read operations run as normal user.
- Mutating system operations (setup, install assets, apply routes, service control, writing `/etc`) run as root via `pkexec` or explicit sudo.
- The app does **not** capture, store, or transmit user passwords.

## Safety controls

- **Idempotent setup**: rerunning setup should converge to desired state.
- **Backups**: managed system files are backed up with timestamped `.bak.smart-routing.*` suffix before overwrite.
- **Atomic writes**: config/resource files are written to temp files and moved into place.
- **Input validation**: interface names, IP addresses, ports, and weights are validated before use.
- **No account mutation**: no `passwd`, `chpasswd`, `usermod`, `faillock`, or account/password management commands.

## Preserved user data

The installer preserves existing user-managed files:
- `~/.config/tun2socks/config.env`
- `~/.config/tun2socks/whitelist.txt`

## Network behavior

- Adds/repairs only managed metric 10 default routes and the `PROXY_IP/32` metric 5 host route.
- Does not disable NetworkManager.
- Does not install firewall rules in v1.

## Reporting

For vulnerabilities, open a private report if hosted on GitHub/GitLab; otherwise file an issue with minimal sensitive detail.
