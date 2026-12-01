# Smart Routing: Glossary

The words this project uses. Use them in the app, the docs and the code. If a word is not here, add it before you use it.

## Core idea

**Smart Routing**
An app that lets one computer use several internet connections at once, so more total speed is available.

**Connection**
Any way the computer reaches the internet: Ethernet, Wi-Fi, a phone tethered by USB, or a phone proxy. Screens say "connection". Code says **link** (a network interface) or **slot** (a scheduler entry, which can be a link or a proxy).
_Avoid in screens_: link, WAN, NIC, interface.

**Flow**
One ongoing conversation with a server, such as one download or one page load. A flow stays on one connection for its whole life. This is why one big download in a browser does not get faster, while many downloads at once do.

**Use (on/off)**
Whether a connection takes part at all. Off keeps it listed but gives it no new flows and stops probing it. Separate from **share**: with "Balance by measured speed" on, shares have no effect, but Use always does.

**Share (weight)**
How large a part of new flows a connection gets. Share 2 gets about twice as many as share 1. Off (0) also keeps a connection out, for files written before Use existed. In code: weight.

**Balance by measured speed (auto weights)**
Weighting connections by what they actually carry instead of the shares you set.

## How sharing works

**Engine**
The one part that carries traffic and decides which connection each new flow uses. It runs in the
background service; the window and `sr` are its clients.
_Avoid_: backend, core.

**Sharing mode**
How apps reach the engine: **VPN mode** (default on Linux; a config without `mode` starts in it),
**Route mode** (kernel routes, lighter, Linux only) or **Off**. The local proxy works in every mode.

**VPN mode**
A virtual network adapter on this computer that every app uses, with no outside server. Many
connections use all links; one connection uses one link.
_Avoid_: tunnel, bonding.

**Virtual adapter**
The network adapter VPN mode adds (`sr0`). It disappears when sharing stops.

**Route mode**
The default route lists every connection and the kernel spreads flows. Cannot use phone proxies
directly, app rules or speed caps.

**Network**
The Wi-Fi network or wired profile a connection is on right now. A connection's name, colour,
share, cap and allowance belong to its network.

## The pieces

**Scheduler**
The pure logic that picks the connection for each new flow: weighted least-busy, with health, speed caps, phone cool-down and game mode. It does no I/O.

**Daemon (background service)**
The Linux service (`sr daemon`, systemd unit `smart-routing.service`) that watches for network changes, probes each connection and applies the route. Screens say "background service".

**Plan**
What the app intends to do with the current connections: which join the route, which are paused or off, and warnings. `sr plan` shows it without changing anything.

**Apply**
Make the computer follow the plan: rewrite the default route. Linux only, needs root.

**Local proxy**
A SOCKS5 and HTTP CONNECT server (`sr proxy`, default `127.0.0.1:1080`) that sends every new connection out through the connection the scheduler picks. It needs no root and is how bonding works on macOS and Windows. `/stats` on the same port returns live JSON.

**Phone proxy**
A SOCKS5 or HTTP proxy app on a phone, listed under `[[proxies]]` in the config. It is one more connection in the scheduler: VPN mode carries every app's TCP through it, and the local proxy uses it in any mode. Route mode cannot use it directly. Not to be confused with a **phone link**: a USB or Bluetooth tether that appears as a network interface (`usb0`, `rndis0`, `ipheth0`, `bnep0`).

**Proxy network**
A network you trust to have your phone's proxy at its gateway. Joining it turns the phone proxy on when it answers; leaving it turns it off. While the phone proxy is in use, that network only carries traffic to the proxy.
_Avoid_: whitelist.

**App rule**
Which connections one app may use, an optional backup connection and an optional speed cap. Apps without a rule use every connection.

**Backup connection**
Used by an app only when its chosen connections are all down.

**Phone cool-down**
Resting a phone connection after long heavy use so the phone does not overheat.

**Game mode**
Keeping each game's UDP traffic on one connection so its source address stays stable.

**Speed cap**
A limit in Mbit/s for one connection (token bucket). 0 means none.

**Data allowance**
How much a connection may carry per day, week or month. Near the end you are warned; when it is
used up the connection gets no new flows until the period resets.

**Display name / colour**
Your own name and colour for a connection, shown instead of the adapter name everywhere.

**Multi-link downloader**
`sr download` and the Download page: one file fetched in ranged blocks over every connection at once, with hedging for slow blocks and retry with backoff.

## Health and activity

**Probe**
A TCP connect to `1.1.1.1:443` or `8.8.8.8:443` (IPv6 equivalents too) made through one connection to check it really reaches the internet. Sends no data. Every 15 s while up, 4 s while down, 120 s for phone proxies.

**Paused connection**
A connection that is up but failing probes, held out until it works again. It rejoins by itself. Not a fault of Smart Routing.
_Avoid_: dead, failed.

**Kernel settings (route mode)**
Two settings route mode sets while it runs: per-flow multipath hashing, so every connection to one server can use a different link, and loose reverse-path filtering (`rp_filter`), so replies to pinned sockets are not dropped. `sr cleanup` puts the previous values back.

**Health**
The Health page and `sr doctor`: checks (connections, gateways, permissions, background service, settings file) each with a status and a fix.

**Support report**
`sr report` or Health → Copy. Checks, connection summary and recent log, with IPv4, IPv6 and MAC addresses masked.

**Activity**
The plain-words history of what changed while the app ran: a connection dropped, returned, appeared, vanished or cooled down. Also shown as desktop alerts if enabled.

**Alert**
A short desktop notification for an Activity event. Activity shows the same news, so an alert the desktop hides loses nothing.

## Interface

**Appearance**
Auto (follow the desktop), Light (paper white) or Dark (carbon with paper-white text).

**Welcome card**
The first-run card on Home. Dismissed with "Got it", stored as `setup_done` in the config.

## People

**Everyday user**
Someone who wants more speed from the connections they have and does not know networking terms. Home is written for them.

**Power user**
Someone who edits `config.toml`, scripts `sr --json`, and reads logs and reports.
