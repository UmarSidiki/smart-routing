# Contributing

Thank you for helping. Smart Routing is a small project that is easy to get started on, and every kind of help counts: a typo, a bug report, a test on your distribution, a translation, a package.

Please read the [Code of Conduct](CODE_OF_CONDUCT.md). To report a **security** problem, do not open an issue: see [SECURITY.md](SECURITY.md).

## Ways to help

- **Try it and tell us.** Install it, and open an issue with what worked and what did not. Run `smart-routing report` and paste the result (it hides your Wi-Fi names, hardware addresses, public addresses and user name).
- **Test on your distribution and desktop.** Only Arch and CachyOS on KDE Plasma have been checked on real hardware.
- **Pick up a known gap:**
  - desktop alerts on GNOME and other desktops,
  - `.deb` and `.rpm` packages, and the AUR release package (see [docs/packaging.md](docs/packaging.md)),
  - a Flatpak that talks to a host install (see the same page),
  - the screen redesign in [docs/design](docs/design/2026-12-01-ux-overhaul-design.md),
  - IPv6 routing, translations.
- **Improve the words.** The app is written for people who do not know networking terms. If something confuses you, that is a bug.

## Before you write code

Read [CONTEXT.md](CONTEXT.md): it lists the words this project uses, and you should use them. Anything a user reads is plain English. For a bigger change, open an issue first to agree the idea. A short design note in `docs/design/` helps for anything that changes how screens or components fit together.

## Set up

```bash
git clone https://github.com/UmarSidiki/smart-routing.git
cd smart-routing
python3 -m venv --system-site-packages .venv      # the system packages provide PyQt6
.venv/bin/pip install -e ".[gui,dev]"
.venv/bin/python -m pytest
./scripts/dev-run.sh                              # run the Rust GUI from this folder
```

`dev-run.sh` lets the app's password-protected buttons run **this folder** with full permission, so your edits take effect. Only use it on a machine you control. Normal installs never do this.

## Tests

- `pytest` runs everything. Tests use the network only on loopback, never the internet.
- **Tests are isolated from your machine.** A fixture in `tests/conftest.py` points every system path and command at scratch space, so the suite behaves the same whether or not Smart Routing is installed. A test that needs its own paths sets them again.
- `tests/test_kernel_netns.py` runs real `ip` commands in a private network namespace (no root needed, your routes are never touched). If your system blocks that, those tests are skipped. On Ubuntu 24.04 run `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0` first. Set `REQUIRE_NETNS=1` to make a skip an error (CI does).
- Anything that runs as root inside a namespace must not write to the real system journal. Stub `routing.log_line` (the namespace tests already do).
- Never run `apply`, `setup` or `service` for real on your own machine to test a change. Use `--dry-run`, or the namespace tests.
- `python scripts/screenshots.py` renders the screens with sample data into `docs/images`. It is a tool, not a test.

## Rules that keep the project safe

These are also in [AGENTS.md](AGENTS.md). The important ones:

1. The `smart-routing` commands and their `--json` output are a stable surface. Add to them. Do not break them.
2. Root never runs code from a folder the user can edit, and never writes to a user's home. Read user files as checked data.
3. Writes to system files are atomic and backed up. Use `fsutil.atomic_write` and `systemd_nm.install_bytes`.
4. The proxy is optional. No feature may depend on it.
5. A desktop alert is a bonus. The app must show the same news without it.
6. One main action per screen. No jargon on Home. Short sentences.
7. The project stays in Python with a standard-library-only core. Please do not add dependencies without discussing it.

## Before you open a pull request

- `ruff check src tests scripts` is clean.
- `shellcheck -S warning scripts/*.sh src/smart_routing/resources/*.dispatcher src/smart_routing/resources/smart-multipath.sh` is clean.
- Tests pass, and you added tests for what you changed.
- You added a line to [CHANGELOG.md](CHANGELOG.md) under "Unreleased".
- If you added a word users will see, it is in [CONTEXT.md](CONTEXT.md).
- Commit messages say what changed and why, in the present tense ("Pause a connection that has no internet").

## Releasing (maintainers)

1. Rename "Unreleased" in the changelog to the version and date, and set `__version__` in `src/smart_routing/__init__.py`.
2. Tag it: `git tag v0.3.0 && git push --tags`.
3. The release workflow checks the tag, the changelog and the tests, then publishes the wheel, the source archive and checksums.
4. Update the AUR packages (see [docs/packaging.md](docs/packaging.md)).
