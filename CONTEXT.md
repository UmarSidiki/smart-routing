# Smart Routing: Glossary

The words this project uses, and what each one means. Use these words in the app, the docs and the code. If a word is not here, add it before you use it.

## Core idea

**Smart Routing**
A Linux app that lets one computer use several internet connections at once, so more total speed is available.

**Connection**
Any way the computer reaches the internet: an Ethernet cable, Wi-Fi, a phone plugged in by USB, or the phone tunnel. The app's screens say "connection". The code says "uplink".
_Avoid_: link, WAN, NIC, interface (in screens shown to normal users).

**Uplink**
A Connection that is working right now: it is up, has an address and has a gateway. Only uplinks share traffic.

**Pool**
The set of uplinks the computer is currently sharing traffic across.

**Share (load balancing)**
Spreading new internet activity across the Pool. Each new activity goes to one uplink. See Flow.

**Flow**
One ongoing conversation with a server, such as one download or one web page load. A flow stays on one uplink for its whole life. This is why one big single download does not get faster, while many downloads at once do.

**Weight**
A number that says how large a share of new flows an uplink gets. Weight 2 gets about twice as many new flows as weight 1. Weight 0 means switched off. The app's screens call this "Share".

## Testing and control

**Speed test**
A short download over each Connection, then over all of them together. It shows megabits per second (Mbps) and how long the first reply takes. It uses a little data on every Connection it tests, including phone connections.

**Connection test**
The same download, read as one word: Working, Slow, or No internet. A Connection can be plugged in and still have no internet.

**Together speed**
The speed when several downloads run at once over the whole Pool. It is often higher than one Connection alone, because each download is a separate Flow.

**Live traffic ("Right now")**
How fast each Connection is sending and receiving at this moment, updated every second. Not a test: it only reads what is already flowing.

**Balance by speed**
Setting every Share from the last Speed test in one step. The fastest Connection gets the largest Share (5×), slower ones get less, never below 1×.

**Activity**
The plain-English history of what Smart Routing did: which Connections it shared, when one dropped out, when the phone proxy came or went. One line per change.

**Switch (on or off)**
A per-connection choice. Off keeps a Connection out of the Pool without unplugging it. It is stored as a Weight of 0.

**Detection (automatic)**
The app finding something by itself: which adapters are Connections, and which Proxy phone is in use. Anything it detects can be overridden by hand.

**Proxy mode**
How the app treats a Proxy phone. Automatic uses one if it is running. Manual uses only the values you typed. Off ignores it completely. Without a Proxy phone, the app still works.

## The phone setup

**Proxy phone** (optional)
A phone (built for a Pixel 8) that offers its mobile data to the computer over its Wi-Fi hotspot, through a proxy program on the phone. Nothing in the app requires one.

**Phone tunnel**
The virtual connection the computer creates so its traffic can travel through the Proxy phone. Created by the tun2socks program. The default name is `tun0`.

**Tunnel loop**
A fault where the tunnel's own traffic is sent back into the tunnel, so nothing gets through. The app exists partly to prevent this.

**Proxy pin**
A special rule that always sends traffic meant for the Proxy phone over the real Wi-Fi connection, never over the Phone tunnel. It is what prevents a Tunnel loop.

**Easy Proxy**
The Android app on the Proxy phone that accepts the computer's traffic. The phone's mobile data only works through it.

**IPv6 bypass**
A fault where a site is reached over IPv6 on the Hotspot Wi-Fi, skipping the Phone tunnel, which only carries IPv4.

**Multi-connection downloader**
A download program (aria2c, qBittorrent, Motrix) that opens many Flows for one file. It is how one large file uses the whole Pool.

**Hotspot Wi-Fi**
The real Wi-Fi connection to the Proxy phone. While the Phone tunnel is on, it carries the tunnel's traffic and is kept out of the Pool.

**Known phone list (whitelist)**
The Wi-Fi network names the app should treat as a Proxy phone. When the computer joins one, the tunnel can start by itself.

## What the app does

**Plan**
What the app intends to do with the current connections: which ones join the Pool, which one is held out, and any warnings. A Plan can be viewed without changing anything.

**Apply**
Make the computer follow the Plan right now. It rewrites the computer's routes.

**Setup**
The one-time install of the pieces that keep Smart Routing working: the routing script, the network-change hook and the system settings. Safe to run again. Also used to repair.

**Verify**
A check that the computer's actual routes match the Plan.

**Smart Routing on/off (main switch)**
The one switch for the whole app. Off means Smart Routing stops managing routes and the computer goes back to normal internet: one connection, chosen by Linux as usual. On means combine again. The choice stays after a reboot.
_Avoid_: daemon. There is no background program to start or stop; the switch is the only thing the user turns on or off.

**Advanced settings**
Everything that is not Home: Connection details, Settings, Check and repair, Activity. Opened from the menu at the top of Home, with a way straight back.

**Setup guide (wizard)**
The five short screens a new user goes through once: Welcome, Your system, Phone proxy, Install, Done. It asks one question at most and needs the password once.

**Health**
The single answer shown on the home screen. One of:
- **Working**: connections are being shared.
- **Turned off**: you switched Smart Routing off. Normal internet is in use. Nothing is wrong.
- **Not sharing**: you want sharing, but it is not happening. Something needs fixing.
- **Needs attention**: sharing works, but something is off, such as a phone the app cannot reach.
- **Not set up yet**: Setup has never run.
_Avoid_: "Off" on its own. It hides whether you chose it or something broke.

**Managed route**
The default internet route that Smart Routing owns. Anything else on the computer is left alone.

## People

**Everyday user**
Someone who wants more speed from the connections they already have and does not know networking terms. The home screen is written for them.

**Power user**
Someone who wants to set weights, edit the proxy settings, read logs and export diagnostics. These live under Advanced.
