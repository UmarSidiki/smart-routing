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

Key modules: `discovery.py` builds the Plan, `routing.py` applies it, `diagnostics.py` runs checks, `installer.py` does Setup, `config.py` reads settings, `plain.py` turns results into plain sentences for the GUI, `ipv6.py` checks the IPv6 bypass, `speedtest.py` runs the connection and speed tests, `program_files.py` installs the root-owned copy and helper that privileged commands run, `state_file.py` keeps the last run, the last phone event and paused connections for the app to show, `health.py` decides when a connection has no internet, `netlink.py` reads kernel network changes, `daemon.py` is the background service, `notify.py` shows desktop alerts from the user's own session, `report.py` builds the redacted support summary.

## Commands

```bash
python3 -m pytest -q          # tests (install pytest first if missing)
ruff check src tests scripts  # lint: real bugs only
./scripts/dev-run.sh          # run the GUI from the source tree
smart-routing status --json   # current state
smart-routing apply --dry-run # preview, changes nothing
```

## Rules

1. **Use the glossary.** In screens, say "connection", not "interface" or "uplink". Say "share", not "weight", on the home screen.
2. **Never run `apply`, `setup` or `service` for real on the user's machine** without being asked. They change routes. Use `--dry-run`, or test in a private network namespace (see `tests/test_kernel_netns.py`). Tests must never write to the real system journal: stub `routing.log_line`.
3. **Do not break the CLI.** Its commands and `--json` output are a stable surface. The GUI reads them.
4. **One main action per screen.** If you add a button to the home screen, remove or demote another.
5. **Writes to system files are atomic and backed up.** Keep it that way.
6. **No stored passwords.** Privileged work goes through `pkexec`.
7. **No hardcoded user paths.** Use `smart_routing.config.user_home()`. It finds the real user even under pkexec and sudo. Files in `resources/` use `@USER_HOME@` and `@USER@`, filled in by Setup.
8. **The phone proxy is optional.** Never make a feature, check or screen depend on `tun2socks` or a proxy. Anything detected automatically must also be changeable by hand.
9. **Tests use the network only on loopback.** Speed tests run against a local server. Do not add tests that call the internet.
10. **Root never runs user-editable code.** Privileged work goes through the helper and the root-owned copy (`program_files.py`, `privileges.with_package_path`). Never `source` a file from a home folder in a root script. Read it as checked data. Never write to a user's home as root. For your own testing from source, use `scripts/dev-run.sh` (it sets `SMART_ROUTING_ALLOW_TREE=1`).
11. **Write plain.** Short sentences. No jargon on the home screen. No dashes as punctuation in user text.

## Known debt

- Privileged mutation actions (like `setup`, `apply`, `shares`) trigger interactive `pkexec` dialogs on real systems; automated tests verify them using headless mocking of `pkexec` arguments rather than host-level execution. Real kernel behavior is tested in private network namespaces (`tests/test_kernel_netns.py`, no root, never touches the host). Those tests skip where the system blocks namespaces. CI sets `REQUIRE_NETNS=1` so they cannot be skipped there.
- Nothing known. Gaps still open are listed in the hardening spec's Status section.
- Upload speed testing is not implemented (download speed testing is supported).
