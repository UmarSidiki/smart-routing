# Packaging

How Smart Routing is, and will be, distributed. Where a package is a draft or untested, it says so.

## What any package must handle

Smart Routing is more than a window. It changes the computer's routes, so a package has to account for:

| Piece | Where it ends up | Who puts it there |
|---|---|---|
| The program (Python package, `smart-routing`, `smart-routing-gui`) | `/usr/lib/python3.x/site-packages` and `/usr/bin` | the package |
| Menu entry and icon | `/usr/share/applications`, `/usr/share/icons` | the package |
| Background service, alert watcher, NetworkManager hook, sysctl file | `/etc`, `/usr/lib/systemd/user` | **Setup**, run once by the user, with a password |

The package installs the program. **Setup** installs the system integration, because it changes network behavior and the user should say yes. When the program is installed by a package, it already lives in a root-owned place, so Setup skips making its own protected copy (`program_files.state()` reports `managed`).

Anyone packaging it must keep it that way: do not enable the service or change routes from a package install script.

## Arch Linux: AUR

Ready: [`packaging/aur/smart-routing-git/PKGBUILD`](../packaging/aur/smart-routing-git/PKGBUILD).

It builds from the latest commit, with the version taken from the code (for example `0.2.0.r57.gabc1234`). Build it from a clone:

```bash
cd packaging/aur/smart-routing-git
makepkg -si
```

### Publishing it on the AUR (for the maintainer)

The AUR needs an account and an SSH key, so this step is done by a person.

1. Create an account at <https://aur.archlinux.org> and add your SSH public key under *My Account*.
2. Clone the empty package repository, copy the files in, and push:

   ```bash
   git clone ssh://aur@aur.archlinux.org/smart-routing-git.git
   cp packaging/aur/smart-routing-git/PKGBUILD smart-routing-git/
   cd smart-routing-git
   makepkg --printsrcinfo > .SRCINFO
   git add PKGBUILD .SRCINFO && git commit -m "Initial import" && git push
   ```
3. Check it with `namcap PKGBUILD` first, and fix anything it reports.

### A release package (`smart-routing`)

Once a version is tagged (for example `v0.3.0`), add a release package. Copy the `-git` PKGBUILD, then:

- name it `smart-routing`, drop `git` from `makedepends` and the `provides`/`conflicts` lines (or swap them),
- set `pkgver` to the tag without the `v`,
- use `source=("$pkgname-$pkgver.tar.gz::https://github.com/UmarSidiki/smart-routing/archive/refs/tags/v$pkgver.tar.gz")`,
- run `updpkgsums` to fill in `sha256sums`,
- build in `$srcdir/smart-routing-$pkgver`, not `$srcdir/$pkgname`.

Do not use `sha256sums=('SKIP')` for a release tarball.

## Flatpak

**Status: draft only. Not built, not tested, not ready for Flathub.**

Files: [`packaging/flatpak/`](../packaging/flatpak/) (manifest, AppStream metadata, which validates).

### The problem

A Flatpak runs in a sandbox. Smart Routing's real work happens outside it:

- it changes the computer's **routing table** (needs root, on the host),
- it asks for a password through the host's **polkit**,
- it installs a **NetworkManager hook** and **systemd services** in `/etc`,
- it reads and writes the host's `/run`.

A Flatpak cannot do any of that. What a Flatpak *can* be is the window: it shows status and settings, and asks the host's `smart-routing` to do the privileged work.

### What that would take

1. **Run host commands from the sandbox.** Inside Flatpak, run `smart-routing` and `pkexec` on the host with `flatpak-spawn --host`. That needs the permission `--talk-name=org.freedesktop.Flatpak`, which is a sandbox escape. Flathub reviewers often refuse it. This is the main risk.
2. **Detect the sandbox in the code.** In Flatpak (the `FLATPAK_ID` variable is set), send privileged commands through `flatpak-spawn --host`, and say plainly when the host program is missing.
3. **A host component.** The user still installs the program on the host (AUR, or later `.deb` or `.rpm`), so the Flatpak is only a front end.

Because of this, a Flatpak is not the right *first* way to ship Smart Routing. Distribution packages come first. The draft manifest exists so the door stays open, and so the pieces that are already right (the app id, the AppStream metadata, the icon) are ready.

### If you want to try the draft

```bash
flatpak install flathub org.kde.Platform//6.11 org.kde.Sdk//6.11 com.riverbankcomputing.PyQt.BaseApp//6.11
flatpak-builder --user --install --force-clean build-dir packaging/flatpak/io.github.umarsidiki.SmartRouting.yml
flatpak run io.github.umarsidiki.SmartRouting
```

That downloads a few gigabytes of runtime.

What has been checked: the manifest parses (`flatpak-builder --show-manifest`), the runtime and base app versions exist on Flathub (6.10 and 6.11 on 2026-12-01), and the AppStream file validates. What has **not** been checked: an actual build. Expect to fix things, and note that Flathub wants a pinned tag or commit as the source, not `main`.

## Other distributions

- **Debian and Ubuntu (`.deb`) and Fedora (`.rpm`):** not done. The Python package builds with standard tools, so a `debian/` directory or an RPM spec is straightforward. The same rule applies: install the program, leave system integration to Setup. Volunteers welcome (see [CONTRIBUTING.md](../CONTRIBUTING.md)).
- **PyPI:** not published. The package has no required dependencies, but PyQt6 and the system tools above must come from the system, so a distribution package is the better route.
