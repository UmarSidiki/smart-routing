# Agent notes

Smart Routing is a Rust workspace in `rust/` (crate map: `rust/README.md`). The old Python app is on the `legacy` branch; do not edit it from `main`.

- Check everything: `./scripts/test.sh` (fmt, clippy `-D warnings`, tests). Run it before saying anything is done.
- Run the window: `./scripts/dev-run.sh` (`smart-routing-gui --page health` opens a page directly). Install: `./scripts/install.sh`.
- Logic lives in `sr-core` (pure: injected clock and RNG, no I/O). OS differences sit behind the `Platform` trait in `sr-platform`. Adapters (processes, sockets, files) stay at the edges.
- `unsafe` is forbidden workspace-wide. Config is TOML (`sr-config`); missing keys use defaults.
- Keep files small, one responsibility each, tests next to the code. No new dependency without a reason.
- Anything a user reads is plain words: see `CONTEXT.md`. Status is never color alone.
- Commit messages say what changed and why. Add a line to `CHANGELOG.md` under "Unreleased".
