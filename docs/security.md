# Security

## What runs with full permission

Only these commands need root, and only on Linux:

| Command | Why |
|---|---|
| `sr daemon` (the `smart-routing.service` unit) | rewrites the default route |
| `sr apply` | the same, once |
| `sr install`, `sr uninstall` | place or remove files in `/usr/local/bin`, `/etc`, `/usr/share` |

Everything else runs as you: the window, `sr proxy`, `sr download`, `sr speedtest`, `sr doctor`, `sr report`, `sr links`, `sr plan`.

## Rules

- **Config is data, never code.** `config.toml` is parsed as TOML with unknown keys ignored and bad values rejected with an error. Nothing in it is executed.
- **No `unsafe`.** The workspace sets `unsafe_code = "forbid"`.
- **One routing change at a time.** Route changes hold an exclusive lock and use `ip route replace`, so a failed change leaves the working route in place.
- **Only the default route is touched.** Other routes and rules are left alone.
- **No secrets in the app.** It stores no passwords. A phone proxy's login lives in your own `config.toml`; make it readable only by you (`chmod 600`).
- **The proxy listens on `127.0.0.1` by default.** Do not bind it to a public address; it has no login of its own.
- **Reports are masked.** `sr report` and Health → Copy replace IPv4, IPv6 and MAC addresses.

## What leaves your computer

- A TCP connect (no data) to `1.1.1.1:443` and `8.8.8.8:443`, and the IPv6 equivalents, through each connection every 15 s (4 s while down) to check it is online.
- The speed test downloads from `speed.cloudflare.com` when you press the button.
- Nothing else. No telemetry, no accounts, no relay servers.

## Known limits

- The systemd unit does not yet use sandboxing options (`ProtectSystem`, `CapabilityBoundingSet`). Adding them is an open task in [CONTRIBUTING.md](../CONTRIBUTING.md).
- Notifications on Linux and macOS call `notify-send` and `osascript` with the event text, which comes from interface names. Names are treated as plain text arguments, not shell input.

To report a security problem privately, see [SECURITY.md](../SECURITY.md).
