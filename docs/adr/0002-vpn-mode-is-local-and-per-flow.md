# 0002: VPN mode is local, with no server, and one connection is one link

Status: accepted 2026-12-02.

## Context

Bonding one TCP connection needs a server at the other end that accepts multiple paths (MPTCP or
a proprietary relay). That needs infrastructure, an account and trust. The alternative is to end
each app connection on this computer and re-dial it over the connection the scheduler picks,
which needs no server at all.

## Decision

VPN mode adds a virtual adapter (`sr0`) and sends all app traffic through it. The engine accepts
each TCP connection and each UDP association, chooses a link with the scheduler, and dials the
remote pinned to that link (`SO_BINDTODEVICE`). The adapter uses `198.18.0.1/30` (the benchmark
range, never routed on the internet) and `/1` halves instead of the default route, so removing
the adapter restores normal routing by itself.

One connection still uses one link: a single large download is not faster. Many connections at
once, which is what a browser, an updater or a download tool makes, use every link.

IPv6 follows the same policy as route mode: balanced when every usable link has it, blocked at
once when some link does not, left alone in On and always blocked in Off. UDP associations stay
on the link chosen by their first datagram (game mode pins a game's source port), and ICMP echo
is answered so `ping` keeps working.

With fewer than two working connections the routes are taken away (the adapter stays) and put
back when a second connection works, so one connection behaves like an ordinary one.

## Consequences

- No server, no account, no data through anyone else's machine.
- Per-app rules can be enforced at the accept step, because the engine sees the app's socket.
- Throughput per connection is bounded by the fastest single link.
- This is Linux-first; macOS and Windows keep the local proxy.
