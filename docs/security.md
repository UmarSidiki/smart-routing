# Security

## What runs with full permission

Only these commands need root, and only on Linux:

| Command | Why |
|---|---|
| `sr daemon` (the `smart-routing.service` unit) | rewrites routes, sets kernel settings and runs the `sr0` adapter |
| `sr apply` | the same route change, once |
| `sr cleanup` | removes our routes and adapters, restores kernel settings |
| `sr install`, `sr uninstall` | place or remove files in `/usr/local/bin`, `/etc`, `/usr/share` |

Everything else runs as you: the window, `sr proxy`, `sr download`, `sr speedtest`, `sr doctor`,
`sr report`, `sr links`, `sr plan`, `sr status`.

The unit is sandboxed: `NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome`,
`PrivateTmp`, `StateDirectory`/`RuntimeDirectory`, a `CapabilityBoundingSet` of only
`CAP_NET_ADMIN`, `CAP_NET_RAW`, `CAP_NET_BIND_SERVICE`, `CAP_SYS_PTRACE` and
`CAP_DAC_READ_SEARCH`, and `DeviceAllow=/dev/net/tun` only. `ProtectKernelTunables` is
deliberately absent: route mode writes two multipath sysctls.

## The control socket

- `/run/smart-routing/control.sock` is mode 0666, so anyone may read the snapshot and the config
  (with proxy passwords replaced by a list of names).
- A change is accepted only from root or from a uid listed in `/etc/smart-routing/users`, which
  `sr install` writes from `SUDO_UID`/`PKEXEC_UID`. The peer uid is read from the socket with
  `SO_PEERCRED`, never from the message.
- The service owns `/etc/smart-routing/config.toml` and writes it atomically with mode 0600. The
  window cannot edit it directly.

## Health fixes

A fix that needs root runs through polkit. It runs `/usr/local/bin/sr` only when that file is
owned by root. If nothing is installed yet, the copy that came with the app is used for the first
install and the result says so; if the installed file is owned by a normal user, the fix refuses
to run it.

## Rules

- **Config is data, never code.** `config.toml` is parsed as TOML with unknown keys ignored and
  bad values rejected. Nothing in it is executed.
- **No `unsafe`.** The workspace sets `unsafe_code = "forbid"`.
- **One routing change at a time.** Route changes hold an exclusive lock and use
  `ip route replace`, so a failed change leaves the working route in place.
- **Only our routes are touched.** Route mode replaces the metric-10 default and adds named IPv6
  blocks; VPN mode adds `/1` routes on `sr0`. Everything else is left alone, and `sr cleanup`
  removes only what we added.
- **A phone proxy's login lives in your config**, which is 0600.
- **The proxy listens on `127.0.0.1` by default.** Do not bind it to a public address; it has no
  login of its own.
- **Reports are masked.** `sr report` and Health → Copy replace IPv4, IPv6 (including
  `::ffff:` mapped addresses) and MAC addresses, and the names you gave connections, Wi-Fi
  network names, USB serials, your user name and home path.

## Reading `/proc`

VPN mode and app rules read `/proc/net/{tcp,tcp6,udp,udp6}`, `/proc/<pid>/fd`,
`/proc/<pid>/cgroup` and `/proc/<pid>/exe` to answer "which app owns this flow". Lookups run only
when at least one app rule exists, and only for sockets that belong to the flow. This needs
`CAP_SYS_PTRACE` and `CAP_DAC_READ_SEARCH`; no file contents are copied or sent anywhere.

## Trusted proxy networks

A proxy network means "if I join this Wi-Fi, trust a proxy at its gateway". Only tick networks
you control: a stranger's router could answer on the proxy port. Scan verifies the protocol
before offering to add anything, and nothing is used until you tick it.

## What leaves your computer

- A TCP connect (no data) to `1.1.1.1:443` and `8.8.8.8:443`, and the IPv6 equivalents, through
  each connection every 15 s (4 s while down) to check it is online.
- The speed test downloads from `speed.cloudflare.com` when you press the button.
- Nothing else. No telemetry, no accounts, no relay servers.

## Known limits

- Notifications on Linux and macOS call `notify-send` and `osascript` with the event text, which
  comes from interface names. Names are treated as plain text arguments, not shell input.
- VPN mode is Linux-only in this version.

To report a security problem privately, see [SECURITY.md](../SECURITY.md).
