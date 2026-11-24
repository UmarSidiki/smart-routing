# AGENTS.md

Guide for AI coding agents working in this repo. Keep this file short. Details live in the linked files.

## What this project is

Smart Routing lets a Linux computer use several internet connections at once. It builds one Linux multipath default route from the active connections. It also protects an optional Pixel phone proxy setup (tun2socks) from routing loops.

Read first:
- [CONTEXT.md](CONTEXT.md): the glossary. Use these words.
- [docs/requirements.md](docs/requirements.md): who it is for, what is wrong, what must be built.
- [docs/architecture.md](docs/architecture.md): how the pieces fit.

## Who it is for

Everyday users first. They do not know networking terms. Anything a user sees must be plain English. Technical terms belong under Advanced only.

## Layout

| Path | What it is |
|---|---|
| `src/smart_routing/` | Core library and CLI (`smart-routing`) |
| `src/smart_routing/resources/` | Files copied to the system by Setup (route script, NetworkManager hook, sysctl, service) |
| `src/smart_routing_gui/app.py` | PyQt6 GUI (`smart-routing-gui`) |
| `scripts/` | install, uninstall, dev-run |
| `tests/` | pytest tests |
| `docs/` | User and design docs |

Key modules: `discovery.py` builds the Plan, `routing.py` applies it, `diagnostics.py` runs checks, `installer.py` does Setup, `config.py` reads settings, `plain.py` turns results into plain sentences for the GUI, `ipv6.py` checks the IPv6 bypass, `speedtest.py` runs the connection and speed tests.

## Commands

```bash
python3 -m pytest -q          # tests (install pytest first if missing)
./scripts/dev-run.sh          # run the GUI from the source tree
smart-routing status --json   # current state
smart-routing apply --dry-run # preview, changes nothing
```

## Rules

1. **Use the glossary.** In screens, say "connection", not "interface" or "uplink". Say "share", not "weight", on the home screen.
2. **Never run `apply`, `setup` or `service` for real on the user's machine** without being asked. They change routes. Use `--dry-run`.
3. **Do not break the CLI.** Its commands and `--json` output are a stable surface. The GUI reads them.
4. **One main action per screen.** If you add a button to the home screen, remove or demote another.
5. **Writes to system files are atomic and backed up.** Keep it that way.
6. **No stored passwords.** Privileged work goes through `pkexec`.
7. **No hardcoded user paths.** Use `smart_routing.config.user_home()`. It finds the real user even under pkexec and sudo. Files in `resources/` use `@USER_HOME@`, filled in by Setup.
8. **The phone proxy is optional.** Never make a feature, check or screen depend on `tun2socks` or a proxy. Anything detected automatically must also be changeable by hand.
9. **Tests use the network only on loopback.** Speed tests run against a local server. Do not add tests that call the internet.
10. **Write plain.** Short sentences. No jargon on the home screen. No dashes as punctuation in user text.

## Known debt

- Privileged mutation actions (like `setup`, `apply`, `shares`) trigger interactive `pkexec` dialogs on real systems; automated tests verify them using headless mocking of `pkexec` arguments and simulated netns environments rather than host-level execution.
- Upload speed testing is not implemented (download speed testing is supported).
