# Troubleshooting

Start with **Health** in the window, or `sr doctor`. Each warning comes with a fix. For a bug report, use `sr report` (addresses are masked).

## "Only one connection is up"

Smart Routing needs two working connections to combine. Connect Wi-Fi and Ethernet, tether a phone by USB, or add a phone proxy. `sr links` shows what it found; a connection needs an address and a gateway.

## A connection shows "Paused"

It is up but fails the online check (a TCP connect to `1.1.1.1:443` and `8.8.8.8:443`). It rejoins by itself when the check passes. If it should work, make sure a firewall or captive portal is not blocking those two addresses.

## "Not running as root"

Routes can only be changed by the background service. Run `sudo sr install` once. The proxy, downloads and speed test work without it.

## "Background service: installed but stopped"

```bash
sudo systemctl restart smart-routing
journalctl -u smart-routing -n 100 --no-pager
```

## My browser download is not faster

Kernel routing assigns a whole connection to one connection. Use the proxy (`sr proxy`, then point the browser at `127.0.0.1:1080`) for many connections, and `sr download URL` for one big file. If a site answers 403 or 429 to `sr download`, lower the number of links with `--links`.

## The proxy will not start

"cannot listen on 127.0.0.1:1080" means something else uses the port. Change **Proxy address** in Settings (or `proxy_listen` in `config.toml`) or stop the other program.

## A phone proxy never goes online

- The address must be `IP:port`, not a hostname, and reachable from the computer.
- Restart `sr proxy` (or stop and start it in the window) after editing `[[proxies]]`.
- Probes run every 120 s for phones, so give it a couple of minutes.

## The window does not open (Linux)

Run `smart-routing-gui` in a terminal and read the message. It needs a Wayland or X11 session. Over SSH there is no display; use the `sr` commands.

## No desktop alerts

Linux uses `notify-send` (package `libnotify` or `libnotify-bin`); macOS uses `osascript`. Windows has no alerts yet. Activity shows the same events either way, and Settings has a switch for alerts.

## Back to normal

`sudo sr uninstall` removes the service. Or `sudo systemctl stop smart-routing` and reconnect the network to get the system's own default route back.
