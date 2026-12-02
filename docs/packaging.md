# Packaging

`./scripts/package-linux.sh` builds `.deb`, `.rpm`, Arch `.pkg.tar.zst` (with [nfpm](https://nfpm.goreleaser.com)), an AppImage (with [appimagetool](https://github.com/AppImage/appimagetool)) and a `.tar.gz` into `dist/`. The files it ships are in `packaging/linux/`; a test keeps the unit and desktop entry identical to what `sr install` writes. The **Linux packages** workflow runs it on Ubuntu 22.04 for x86_64 and aarch64 (glibc 2.35 or newer) and publishes a GitHub release with SHA-256 checksums on every push to `main`, tagged `v<version>-<build>` (version from `rust/crates/sr-cli/Cargo.toml`, build number from the run, so each package upgrades the last). This page records what a package must do.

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
| Arch / CachyOS | `.pkg.tar.zst` on each release (`sudo pacman -U`); not on the AUR yet |
| Debian / Ubuntu (`.deb`) | on each release (`sudo apt install ./smart-routing_*.deb`) |
| Fedora / openSUSE (`.rpm`) | on each release (`sudo dnf install ./smart-routing-*.rpm`) |
| AppImage | on each release; opens the window, `sudo ./Smart_Routing-*.AppImage sr install` adds the service |
| Flatpak | not planned for the routing service: a sandbox cannot change host routes. It could package the window and proxy only |
| macOS | build from source; no signed app yet |
| Windows | build from source; no installer yet |

## Release checklist

1. `./scripts/test.sh` is green.
2. Changelog "Unreleased" is renamed to the version and date.
3. Bump `version` in the crates' `Cargo.toml` and push to `main`; the **Linux packages** workflow builds every package and publishes the release with checksums.
