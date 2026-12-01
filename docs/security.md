# Security

## Privilege model

- Status/read operations run as normal user.
- Mutating system operations (setup, install assets, apply routes, service control, writing `/etc`) run as root via `pkexec` or explicit sudo.
- The app does **not** capture, store, or transmit user passwords.
- Root never runs code from a folder the user can edit. Setup installs a root-owned copy of the program in `/usr/lib/smart-routing/` and a helper at `/usr/libexec/smart-routing/helper`. A polkit policy (`org.smartrouting.manage`) names that helper, so the password prompt is clear and one approval covers several actions. The helper allows only a fixed list of commands.
- `setup` is the one command that runs from the app's own folder, because it installs the copy. Run it only from software you trust. Distro packages install the code in a root-owned place already, so no extra copy is made.
- The route script reads `~/.config/tun2socks/config.env` as plain data and checks every value. It never runs the file as code, and it ignores the file if it is a link.
- Developers can set `SMART_ROUTING_ALLOW_TREE=1` to run the source folder as root. `scripts/dev-run.sh` does this. Never set it on a normal install.

## Safety controls

- **Idempotent setup**: rerunning setup should converge to desired state.
- **Backups**: managed system files are backed up with timestamped `.bak.smart-routing.*` suffix before overwrite.
- **Atomic writes**: config/resource files are written to temp files and moved into place.
- **Input validation**: interface names, IP addresses, ports, and weights are validated before use.
- **No account mutation**: no `passwd`, `chpasswd`, `usermod`, `faillock`, or account/password management commands.

## Connection checks (privacy)

The background service checks that each connection really reaches the internet. Every 15 seconds it opens a TCP connection to `1.1.1.1:443` and `8.8.8.8:443` over each connection. It sends no data, and it only needs one of them to answer. Those two operators can see your public address connect, as for any website visit.

- Turn it off with `HEALTH_CHECK="off"` in `~/.config/tun2socks/config.env`. Connections are then never paused.
- Use other addresses with `HEALTH_TARGETS="address:port,address:port"`. Plain IPv4 addresses only, so a DNS problem is never mistaken for a connection problem.
- The service is sandboxed by systemd: read-only system and home folders, only the network and read-settings capabilities, and no new privileges.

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
