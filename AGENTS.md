# Agent notes

Smart Routing is a Rust workspace in `rust/` (crate map: `rust/README.md`).

- Check everything: `./scripts/test.sh` (fmt, clippy `-D warnings`, tests). Run it before saying anything is done.
- Run the window: `./scripts/dev-run.sh` (`smart-routing-gui --page health` opens a page directly). Install: `./scripts/install.sh`.
- Logic lives in `sr-core` (pure: injected clock and RNG, no I/O). OS differences sit behind the `Platform` trait in `sr-platform`. Adapters (processes, sockets, files) stay at the edges.
- `unsafe` is forbidden workspace-wide. Config is TOML (`sr-config`); missing keys use defaults.
- Keep files small, one responsibility each, tests next to the code. No new dependency without a reason.
- Anything a user reads is plain words: see `CONTEXT.md`. Status is never color alone.
- Never run `sr install`, `sr apply`, `sr daemon`, `sr cleanup` or the window against this machine's
  real routing while testing. Kernel and TUN tests belong in a private network namespace
  (`unshare -Urn`), as `scripts/test-netns.sh` will do; they must never touch the host's routes,
  config or journal.
- Commit messages say what changed and why. Add a line to `CHANGELOG.md` under "Unreleased".
