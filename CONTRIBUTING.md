# Contributing

Thank you for helping. Every kind of help counts: a typo, a bug report, a test on your system, a translation, a package.

Please read the [Code of Conduct](CODE_OF_CONDUCT.md). To report a **security** problem, do not open an issue: see [SECURITY.md](SECURITY.md).

## Ways to help

- **Try it and tell us.** Install it, and open an issue with what worked and what did not. Run `sr report` and paste the result (addresses are masked).
- **Test on real systems.** The Linux route code has run on Arch/CachyOS. macOS and Windows have never run on real machines; reports from there are the most valuable thing you can send.
- **Pick up a known gap** (see [docs/requirements.md](docs/requirements.md)):
  - Windows: bind outgoing connections to an adapter in the downloader (`reqwest`'s `.interface()` is Unix only),
  - desktop notifications on Windows,
  - AUR, `.deb`, `.rpm` and Flatpak packages ([docs/packaging.md](docs/packaging.md)),
  - hardening options for the systemd unit,
  - translations.
- **Improve the words.** If something confuses you, that is a bug.

## Before you write code

Read [CONTEXT.md](CONTEXT.md) and [AGENTS.md](AGENTS.md). For a bigger change, open an issue first to agree the idea.

## Set up

```bash
git clone https://github.com/UmarSidiki/smart-routing.git
cd smart-routing
./scripts/test.sh          # fmt, clippy -D warnings, tests (needs Rust 1.83+)
./scripts/dev-run.sh       # open the window from this folder
```

## Layout

```
rust/crates/
  sr-core      pure scheduler, limiter, allowances, download planner
  sr-linux     link discovery, route plan, `ip route` commands, identity
  sr-platform  Linux / macOS / Windows adapter
  sr-api       control protocol and the socket client
  sr-daemon    probes, events, engine, service loop, control socket
  sr-proxy     SOCKS5 + HTTP proxy, upstreams and remote DNS
  sr-vpn       VPN mode: sr0, per-flow TCP/UDP relays
  sr-apps      /proc app lookup for app rules
  sr-dl        multi-link downloader, speed test
  sr-config    TOML config
  sr-diag      health checks and masked report
  sr-install   installer
  sr-cli       the `sr` command
  sr-gui       the egui window
```

## Tests

- Unit tests sit in each file's `tests` module or a `tests.rs` beside it. Pure logic is tested with a fake clock and no network.
- Network tests use loopback only, never the internet.
- Never run `sr apply`, `sr install`, `sr daemon`, `sr cleanup` or the window against your real routing to test a change; use `--dry-run` or the tests. Kernel and TUN tests belong in a private network namespace (`unshare -Urn`) and must not touch the host's routes, config or journal.
- CI runs `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test` on Linux, macOS and Windows.

## Rules that keep the project safe

1. `sr` commands and their `--json` output are a stable surface. Add to them; do not break them.
2. Only the daemon and installer run as root. Anything else must work without it.
3. Config is read as checked data. Never execute it.
4. `unsafe` is forbidden. Prefer an existing, maintained crate over hand-rolled code.
5. Every new setting has a default; old config files must keep working.
6. A desktop alert is a bonus: Activity must show the same news without it.
7. Plain words on screen. Status is icon plus word, never color alone.

## Before you open a pull request

- `./scripts/test.sh` passes, and you added tests for what you changed.
- You added a line to [CHANGELOG.md](CHANGELOG.md) under "Unreleased".
- If you added a word users will see, it is in [CONTEXT.md](CONTEXT.md).
- Commit messages say what changed and why, in the present tense ("Pause a connection that has no internet").

## Releasing (maintainers)

1. Rename "Unreleased" in the changelog to the version and date, and bump `version` in `rust/Cargo.toml` crates.
2. Run `./scripts/test.sh`, then tag: `git tag v0.2.0 && git push --tags`.
3. Build release binaries per platform with `cargo build --release` and attach them with checksums.
