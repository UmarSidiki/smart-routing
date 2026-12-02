#!/usr/bin/env bash
# Build Linux packages into dist/: .deb, .rpm, Arch .pkg.tar.zst (with nfpm), an AppImage (with
# appimagetool) and a plain .tar.gz. A tool that is missing is skipped with a note.
#
#   ./scripts/package-linux.sh            # version from rust/crates/sr-cli/Cargo.toml
#   VERSION=1.2.3 RELEASE=7 ./scripts/package-linux.sh   # RELEASE: build number, default 1
#   BIN_DIR=path/to/release ./scripts/package-linux.sh   # package binaries already built
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' rust/crates/sr-cli/Cargo.toml | head -n1)}"
VERSION="${VERSION#v}"
RELEASE="${RELEASE:-1}"
case "$(uname -m)" in
    x86_64) ARCH=amd64 APPIMAGE_ARCH=x86_64 ;;
    aarch64 | arm64) ARCH=arm64 APPIMAGE_ARCH=aarch64 ;;
    *) echo "Unsupported machine: $(uname -m)" >&2; exit 1 ;;
esac

if [[ -z "${BIN_DIR:-}" ]]; then
    cargo build --release --locked --manifest-path rust/Cargo.toml --bin sr --bin smart-routing-gui
    BIN_DIR="$ROOT/rust/target/release"
fi
DIST="$ROOT/dist"
STAGE="$DIST/stage"
rm -rf "$DIST"
mkdir -p "$STAGE"
install -m 755 "$BIN_DIR/sr" "$BIN_DIR/smart-routing-gui" "$STAGE/"
export ARCH VERSION RELEASE

# Distro packages.
if command -v nfpm >/dev/null; then
    for kind in deb rpm archlinux; do
        nfpm package --config packaging/linux/nfpm.yaml --packager "$kind" --target "$DIST/"
    done
else
    echo "nfpm not found (https://nfpm.goreleaser.com): skipping .deb, .rpm and Arch packages." >&2
fi

# AppImage: both programs, the window by default.
if command -v appimagetool >/dev/null; then
    app="$DIST/AppDir"
    mkdir -p "$app/usr/bin"
    install -m 755 "$STAGE/sr" "$STAGE/smart-routing-gui" "$app/usr/bin/"
    install -m 755 packaging/linux/AppRun "$app/AppRun"
    install -m 644 packaging/linux/smart-routing.desktop "$app/smart-routing.desktop"
    install -m 644 rust/crates/sr-gui/assets/logo.png "$app/smart-routing.png"
    ln -s smart-routing.png "$app/.DirIcon"
    ARCH="$APPIMAGE_ARCH" appimagetool --no-appstream "$app" \
        "$DIST/Smart_Routing-$VERSION-$RELEASE-$APPIMAGE_ARCH.AppImage"
    rm -rf "$app"
else
    echo "appimagetool not found (https://github.com/AppImage/appimagetool): skipping the AppImage." >&2
fi

# Plain archive: the programs plus the files `sr install` would write, for any distro.
tarname="smart-routing-$VERSION-$RELEASE-linux-$APPIMAGE_ARCH"
tardir="$DIST/$tarname"
mkdir -p "$tardir"
install -m 755 "$STAGE/sr" "$STAGE/smart-routing-gui" "$tardir/"
install -m 644 LICENSE THIRD-PARTY-NOTICES.md "$tardir/"
printf 'Run the window: ./smart-routing-gui\nInstall system-wide with the background service: sudo ./sr install\n' >"$tardir/README.txt"
tar -C "$DIST" -czf "$DIST/$tarname.tar.gz" "$tarname"
rm -rf "$tardir" "$STAGE"

(cd "$DIST" && sha256sum -- * >SHA256SUMS)
echo "Packages in $DIST:"
ls -1 "$DIST"
