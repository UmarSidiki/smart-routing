# Flatpak (draft)

**Not built, not tested, not ready for Flathub.** Read [docs/packaging.md](../../docs/packaging.md#flatpak) first: a Flatpak cannot change the computer's routes from inside its sandbox, so this can only ever be the window, with the real work done by a host install.

- `io.github.umarsidiki.SmartRouting.yml`: the manifest (a draft).
- `io.github.umarsidiki.SmartRouting.metainfo.xml`: AppStream metadata. It validates: `appstreamcli validate --no-net` .
