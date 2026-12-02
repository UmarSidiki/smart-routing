# Packaging

Today the only supported install is building from source (see [Installation](installation.md)). This page records what a package must do, so one can be added without guessing.

## What a package contains

| Path | From |
|---|---|
| `/usr/bin/sr`, `/usr/bin/smart-routing-gui` | `cargo build --release` outputs |
| `/usr/lib/systemd/system/smart-routing.service` | `sr-install` writes the unit text; a package should ship the same text with `ExecStart=/usr/bin/sr daemon` and `ExecStopPost=/usr/bin/sr cleanup` |
| `/usr/share/applications/smart-routing.desktop` | same, with `Exec=smart-routing-gui` |
| `/usr/share/icons/hicolor/scalable/apps/smart-routing.svg` | `rust/crates/sr-gui/assets/logo.svg` |
| `/etc/smart-routing/config.toml` | optional, mode 0600 (it can hold proxy passwords), marked as a config file so upgrades keep edits |
| `/etc/smart-routing/users` | optional; the uid allowed to change settings without root. `sr install` writes it from `SUDO_UID`; a package without it leaves changes to group/root policy |
| `/usr/share/doc/smart-routing/THIRD-PARTY-NOTICES.md` | licences, including Apache-2.0 for `tun-rs` and `ipstack` |

Runtime dependency: `iproute2` (Linux). VPN mode needs `/dev/net/tun` and `CAP_NET_ADMIN` (the
unit requests it), and so does route mode. Build dependencies: Rust 1.83+ and a C toolchain (the
TLS library `ring` compiles C). Packages should not call `sr install`; they place the files
themselves and let the distro enable the unit. The unit's sandbox expects
`StateDirectory=smart-routing` and `RuntimeDirectory=smart-routing`, which systemd creates.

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
