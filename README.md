# Smart Routing

Smart Routing lets your Linux computer use more than one internet connection at the same time.

Plug in Ethernet, join Wi-Fi, connect a phone by USB. Smart Routing shares your internet activity across all of them. You get more total speed, and if one connection drops, the others keep going. No VPN, no data cap, no account.

## What you will see

Home is the only screen you need. At the top: the **Smart Routing on/off** switch, and **Advanced settings** for everything else (Connection details, Settings, Check and repair, Activity).

Home answers one question: is it working?

- **Working, sharing 3 connections.** Nothing to do.
- **Needs attention.** Press "Fix it".
- **Not set up yet.** Press "Set up Smart Routing". You only do this once.
- **Turned off.** You switched it off. Your computer uses normal internet. Press "Turn on".

Under that is a short list of your connections and which ones are being shared. Plug something in or unplug it, and the list updates by itself.

## What to expect

Smart Routing spreads many activities across your connections. It does not split one activity in two.

- Many downloads, several apps, or a torrent at once: all your connections get used.
- One big download in a browser: it uses one connection, so it is not faster.

To speed up one big file, use a downloader that opens many connections for it, such as `aria2c`, qBittorrent or Motrix:

```bash
aria2c -x 16 -s 16 "<download-url>"
```

If a site refuses with an error 403 or 429, lower 16 to 4.

## Test your speed

Press **Test speed** on the Home screen. Smart Routing downloads from a test server for a few seconds over each connection, then over all of them together. You see the speed next to each connection, and a line like "All together: 19 Mbps".

It also finds slow connections. If one is slow or not answering, untick it in the Sharing column to stop using it.

```bash
smart-routing speedtest              # each connection, then all together
smart-routing speedtest --quick      # shorter, uses less data
smart-routing speedtest --iface eno1 # one connection
```

The test uses real data on every connection, including a phone on mobile data. Roughly 10 to 60 MB per connection. The default server is `speed.cloudflare.com`. You can change the address in Settings.

## Change how much each connection is used

On Home, each shared connection has a **Share** drop-down, from 1× (normal) to 5×. A connection at 3× gets about three times as many new downloads as one at 1×. It asks for your password once, then applies straight away.

After a speed test, **Use these speeds as shares** sets all of them in one step: the fastest connection gets 5×, slower ones less.

From the terminal:

```bash
smart-routing shares eno1=3 tun0=1   # set several at once
```

## See what is happening

- **Home, Right now:** live download and upload speed per connection, updated every second.
- **Details:** a plain summary of how your internet is set up, every connection with its address and data used since you opened the app, and a list of system checks. Raw routes are under "Show technical details".
- **Activity:** one line per change, such as "Sharing across: Phone (USB), Phone tunnel." Tick "Show technical lines" for the raw log.

## Switch a connection off

Untick it in the Sharing column on Home. It stays plugged in but Smart Routing stops using it. Tick it again to bring it back. From the terminal: `smart-routing switch <name> off` and `on`.

## Install

Arch Linux and CachyOS are supported first. You need NetworkManager and systemd.

```bash
cd "Smart Routing"
./scripts/install.sh
```

That installs anything missing, adds Smart Routing to your app menu and opens it. The first time it opens, a short setup guide walks you through everything:

1. **Welcome:** the connections it found.
2. **Your system:** what is ready and what will be installed.
3. **Phone proxy:** one question. Answer "No" and it skips the phone files. Answer "Yes" and it can install tun2socks for you.
4. **Install:** one button, one password prompt.
5. **Done:** test your speed.

You can run the guide again any time: **Advanced settings, Run setup again**.

## Remove it

**Advanced settings, Check and repair, Remove Smart Routing from this computer.** It shows what it will do first, then asks for your password once. It:

- removes Smart Routing's routes, so your computer is back on normal internet,
- deletes the files Setup installed,
- removes only the lines it added to your own phone auto-detect script, and keeps the script,
- puts your original phone tunnel service back if Setup replaced it,
- keeps your settings in `~/.config/tun2socks`.

From the terminal: `smart-routing uninstall --dry-run` to preview, `smart-routing uninstall` to do it. `./scripts/uninstall.sh --all` does that and then removes the app.

Prefer the terminal?

```bash
smart-routing check                              # what is missing?
sudo smart-routing setup --install-deps
smart-routing verify                             # is it working?
```

## Using a phone as your internet?

You do not need a phone. Smart Routing works with any mix of connections, and it never asks for a phone proxy. A phone is just one more connection. Two cases are built in.

**A phone plugged in by USB.** It shows up as a normal connection. Nothing extra to do.

**A phone sharing mobile data through a proxy app.** This is the Pixel 8 and Easy Proxy case. The computer joins the phone's Wi-Fi hotspot and `tun2socks` turns the proxy into a tunnel. Smart Routing adds that tunnel as one more connection and stops it from looping. Details are under [Phone setup](#phone-setup-advanced).

In Settings, "Phone proxy (optional)" has three modes:

- **Automatic** (default): uses a phone proxy if one is running, and finds its address by itself.
- **Manual**: uses only the address you type.
- **Off**: ignores any phone proxy. Your other connections are still shared.

`smart-routing proxy detect` shows what Automatic would find.

## Turn it off

Flip the switch at the top of Home, or run `smart-routing off`. Smart Routing removes its own route and your computer goes back to normal internet. It stays off after a restart, until you turn it on (`smart-routing on`).

## Everyday commands

```bash
smart-routing status                  # what is happening now
smart-routing apply --dry-run         # preview, changes nothing
smart-routing apply                   # do it now
smart-routing weights set <name> 3    # give one connection a bigger share
smart-routing logs -n 120             # recent activity
```

Add `--json` to `status`, `check`, `verify`, `apply` and `setup` for machine-readable output.

## Giving a connection a bigger share

If one connection is faster, give it a higher number. With Ethernet at 3 and Wi-Fi at 1, about 3 in 4 new downloads use Ethernet. Open Advanced, Settings and shares, or run `smart-routing weights set`. Connections you do not list get 1.

## If something is wrong

Press "Fix it" on the Home screen. If that does not help, see [Troubleshooting](docs/troubleshooting.md). You can also open Advanced, Logs, Export diagnostics, and attach the file to a bug report.

Some websites may skip your phone connection if the phone's Wi-Fi has a public IPv6 address.

The Home screen shows a "Fix this" button for it. From the terminal:

```bash
smart-routing ipv6 check
smart-routing ipv6 fix
```

## Is it safe?

- It never stores your password. It uses the system password prompt.
- It backs up any system file before changing it.
- It is safe to run setup again.
- It manages one default route and one phone route. Everything else is left alone.

More in [Security](docs/security.md).

## Phone setup (advanced)

When the phone tunnel (`tun0`) is up, Smart Routing:

1. Finds the real Wi-Fi connection that reaches the phone.
2. Pins traffic for the phone to that Wi-Fi, so the tunnel can never loop.
3. Leaves that Wi-Fi out of the shared set, and adds the tunnel in its place.

When the tunnel is down, it removes the pin and that Wi-Fi joins the shared set again.

Settings live in `~/.config/tun2socks/config.env`. The list of phone Wi-Fi names lives in `whitelist.txt` next to it. Setup never overwrites either file. Setup keeps your existing proxy auto-detect script and adds one line to it.

## Technical details

- A Linux multipath default route at metric 10, one `nexthop` per connection.
- The phone pin is a `/32` host route at metric 5.
- `net.ipv4.conf.all.rp_filter=2` and `net.ipv4.fib_multipath_hash_policy=1`, so sharing is per connection and not per packet.
- NetworkManager dispatcher scripts rerun it on every network change.
- Files it manages: `/usr/local/bin/smart-multipath.sh`, `/usr/local/bin/smart-routing`, `/etc/sysctl.d/99-multipath.conf`, `/etc/NetworkManager/dispatcher.d/90-smart-multipath`, `/etc/NetworkManager/dispatcher.d/99-tun2socks`, `/etc/systemd/system/tun2socks.service`, `/etc/smart-multipath.weights`.

## For contributors and AI agents

- [AGENTS.md](AGENTS.md): how to work in this repo
- [CONTEXT.md](CONTEXT.md): the words this project uses
- [docs/requirements.md](docs/requirements.md): who it is for and what to build
- [docs/architecture.md](docs/architecture.md): how the pieces fit
- [docs/installation.md](docs/installation.md): install details

## License

MIT. See [LICENSE](LICENSE).
