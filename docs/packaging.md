# Packaging

Today the only supported install is building from source (see [Installation](installation.md)). This page records what a package must do, so one can be added without guessing.

## What a package contains

| Path | From |
|---|---|
| `/usr/bin/sr`, `/usr/bin/smart-routing-gui` | `cargo build --release` outputs |
| `/usr/lib/systemd/system/smart-routing.service` | `sr-install` writes the unit text; a package should ship the same text with `ExecStart=/usr/bin/sr daemon` |
| `/usr/share/applications/smart-routing.desktop` | same, with `Exec=smart-routing-gui` |
| `/etc/smart-routing/config.toml` | optional, marked as a config file so upgrades keep edits |

Runtime dependency: `iproute2` (Linux). Build dependencies: Rust 1.83+ and a C toolchain (the TLS library `ring` compiles C). Packages should not call `sr install`; they place the files themselves and let the distro enable the unit.

## Status by target

| Target | State |
|---|---|
| Source build | works, `./scripts/install.sh` |
| Arch / CachyOS (AUR) | not published; a `PKGBUILD` that runs `cargo build --release --locked` is the plan |
| Debian / Ubuntu (`.deb`) | not started; `cargo-deb` is the likely route |
| Fedora / openSUSE (`.rpm`) | not started; `cargo-generate-rpm` is the likely route |
| Flatpak | not planned for the routing service: a sandbox cannot change host routes. It could package the window and proxy only |
| macOS | build from source; no signed app yet |
| Windows | build from source; no installer yet |

## Release checklist

1. `./scripts/test.sh` is green.
2. Changelog "Unreleased" is renamed to the version and date.
3. `cargo build --release --locked` on each platform; publish the binaries with SHA-256 checksums.
4. Update the distro packages above.
