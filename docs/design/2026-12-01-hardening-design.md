# Hardening design

Goal: make Smart Routing reliable and safe enough for an open source release. Python only. No new dependencies.

## Findings that drive this

- Root runs code the user can edit: `smart-multipath.sh` does `source` on `~/.config/tun2socks/config.env`.
- Root writes into the user's home: the phone hook runs `sed -i` on that file.
- Privileged commands run Python from a user-writable folder (`PYTHONPATH` set to the source tree).
- The shipped proxy hook had one person's username built in.
- Route logic exists twice (bash and Python) and drifts.
- A connection that is up but has no internet is never removed.
- A busy lock drops the later event, so routes can go stale.
- The default route is cleared before it is replaced.
- Notifications are sent by root with `sudo -u <user> notify-send`. Failures are hidden.

## Phases

| Phase | What |
|---|---|
| 0 Baseline | Dev environment, green tests, honest docs. |
| 1A Quick fixes | Remove the hardcoded user. Replace `nc`. Parse config as checked data. Replace routes before deleting. Small bug fixes. Log banner failures. |
| 1B Root-owned code | Setup installs a root-owned copy of the code (a plain folder, because a zip cannot read the bundled resource files). A fixed helper and a polkit policy run it. |
| 2 One apply path | `smart-routing apply` is the only implementation. Bash becomes a shim. A "work pending" mark folds bursts of events together. `/run/smart-routing/state.json` holds the last run and the last phone event. (No separate `poke` command: `apply` already folds bursts.) |
| 3 Service | A hardened systemd service. Netlink wake-ups. Health checks with hysteresis. Fails static. |
| 4 Alerts | A user-side `.path` unit and oneshot send banners. Do Not Disturb awareness per desktop. A status line in the app is the fallback. |
| 5 Project grade | Lint, netns tests, releases, project files. |

## Rules for every phase

- Phone proxy stays optional. No check depends on it.
- CLI changes are additive. `--json` stays stable.
- Root never writes to a user's home. Root never runs user-editable files as code.
- Tests use loopback or network namespaces only. No internet.
- User text is plain.

## Health check design (Phase 3)

- Probe each connection with a TCP connect bound to that connection.
- Default targets: port 443 on two well-known hosts. Either answering is healthy. Changeable under Advanced. On by default with a plain first-run explanation.
- Drop after 3 failures. Restore after 2 successes. Rate limit route changes.
- Never remove the last connection. If every probe fails at once, keep the routes.

## Out of scope

Rust, `.deb` and `.rpm`, translations, IPv6 policy routing, a GUI split.

## Status

All phases are built. Differences from the first plan:

- 1B uses a plain copied folder, not a zipapp (a zip cannot read the bundled resource files).
- 2 has no separate `poke` command: `apply` itself folds bursts together.
- 3 serves one owner, set by `SMART_ROUTING_HOME` in the service unit, instead of a recorded uid.
- The phone tunnel is health checked too: the service connects to the proxy's own address over the real connection to the phone (Wi-Fi or USB cable), never through the tunnel, so a paused tunnel can come back. A closed proxy app pauses only the tunnel.
- The phone hook no longer edits the user's config. It records the phone's address in `/run/smart-routing/phone.env` (`smart-routing phone-address`), which the tunnel service reads after the user's own settings.
- Checked for real, in private network namespaces: the service as root reacting to kernel events and pausing a dead uplink, and the unit files being enabled (on a scratch root, not the real system).
- Known gaps, left for later: IPv6 policy routing; `.deb` and `.rpm` packages; translations; a real project URL in the PKGBUILD (there is no git remote to take it from); alerts verified live only on KDE.
