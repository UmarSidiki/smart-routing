# Agent notes

Smart Routing is a Rust workspace in `rust/` (see `rust/README.md` for the crate map).
The old Python app is on the `legacy` branch.

- Check everything: `./scripts/test.sh` (fmt, clippy `-D warnings`, tests).
- Run the GUI: `./scripts/dev-run.sh`. Build and install: `./scripts/install.sh`.
- Logic lives in `sr-core` (pure, injected clock and RNG). OS differences sit behind the `Platform` trait in `sr-platform`.
- `unsafe` is forbidden workspace-wide. Config is TOML (`sr-config`).
