# Troubleshooting

Start with **Health** in the window, or `sr doctor`. Each warning comes with a fix. For a bug
report, use `sr report` (addresses, network names, serials, user names and home paths are
masked).

## "Only one connection is up"

Smart Routing needs two working connections to combine. Connect Wi-Fi and Ethernet, tether a
phone by USB, or add a phone proxy. `sr links` shows what it found; a connection needs an address
and a gateway.

## A connection shows "Paused"

It is up but fails the online check (a TCP connect to `1.1.1.1:443` and `8.8.8.8:443`). It rejoins
by itself when the check passes. If it should work, make sure a firewall or captive portal is not
blocking those two addresses. `sr cleanup` puts normal routing back if you need it now.

## "Not running as root"

Routes can only be changed by the background service. Run `sudo sr install` once. The proxy,
downloads and speed test work without it.

## "Background service: installed but stopped"

```bash
sudo systemctl restart smart-routing
journalctl -u smart-routing -n 100 --no-pager
```

## The speed test fails on every connection

- It measures real adapters, not a phone proxy. A USB tether that has no direct internet is skipped when its probes say it is down; use its proxy for browsing.
- If Cloudflare answers 403 or the server is limiting requests, try `sr speedtest --links wlan0` or give another file: `sr speedtest https://example.com/10MB.bin`.

## My browser download is not faster

A browser downloads a file over one network connection, and one network connection always
stays on one of your links: splitting it would need a server at the other end. Many connections
together (pages, apps, several downloads) use all links. In VPN mode every app is covered
automatically; with the local proxy, point the browser at `127.0.0.1:1080`.

To make one big download faster:

- In Chrome, Edge or Brave, open `chrome://flags/#enable-parallel-downloading` (`edge://` or
  `brave://`), set it to Enabled and relaunch. A large download then opens several connections,
  and VPN mode spreads them across links.
- Or use `sr download URL`, which fetches parts of the file over every link. If a site answers
  403 or 429, lower the number of links with `--links`.

## The proxy will not start

"cannot listen on 127.0.0.1:1080" means something else uses the port. Change the address on the
**Proxy** page (or `proxy_listen` in `config.toml`) or stop the other program. With the service
running, the service owns the proxy; changing `proxy_listen` takes effect on the next start.

## A phone proxy never goes online

- If you named `networks`, join one of them. The proxy is looked for at that network's gateway,
  so it must be running there and reachable from the computer.
- If you used `addr`, it must be `IP:port`, not a hostname.
- The proxy is probed over the phone's own adapter. A firewall on the phone can block it.
- Changes apply without restarting the proxy; give it a couple of minutes for the phone probe.
- The plan's warnings say which of these it is ("join one of its networks", "did not answer").

## VPN mode says it paused

With fewer than two working connections, VPN mode takes its routes away and leaves `sr0` in
place, so one connection behaves normally. It resumes three seconds after a second connection
works. Nothing is broken.

## VPN mode is on but `sr0` is missing

Health reports this as a failure. Restart the service:

```bash
sudo systemctl restart smart-routing
journalctl -u smart-routing -n 100 --no-pager
```

If the tunnel cannot be created, the log says why (missing `/dev/net/tun`, no
`CAP_NET_ADMIN`, or another program using the name).

## Another VPN is running

WireGuard, Tailscale or another VPN that owns the default route can fight with VPN mode. Health
warns when it sees another tunnel adapter. Turn the other VPN off while sharing, or choose Route
mode.

## Data limit reached

The connection used its allowance for the current day, week or month and gets no new flows until
the period resets. Raise the allowance or press **Reset usage** on the connection card. Usage is
kept in `/var/lib/smart-routing/usage.json`.

## An app is set to a connection that is offline

Its rule allows only connections that are not usable right now. The backup (if set) is used when
all chosen connections are down. Check the Apps page and `sr apps`.

## The window does not open (Linux)

Run `smart-routing-gui` in a terminal and read the message. It needs a Wayland or X11 session.
Over SSH there is no display; use the `sr` commands.

## No desktop alerts

Linux uses `notify-send` (package `libnotify` or `libnotify-bin`); macOS uses `osascript`.
Windows has no alerts yet. Activity shows the same events either way, and Settings has a switch
for alerts.

## Back to normal

```bash
sudo sr cleanup
```

removes Smart Routing's default route, IPv6 blocks and `sr0`, and restores the kernel settings
the service changed. `sudo systemctl stop smart-routing` also runs it through `ExecStopPost`.
`sudo sr uninstall` removes the service and files; the config stays in `/etc/smart-routing`.
