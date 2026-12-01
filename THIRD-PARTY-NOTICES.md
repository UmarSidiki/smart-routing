# Third-party notices

Smart Routing is MIT licensed (see [LICENSE](LICENSE)). It bundles or links the following work.

## Bundled in the window

| Work | Licence | Where |
|---|---|---|
| [Inter](https://rsms.me/inter/) | SIL Open Font License 1.1 | `rust/crates/sr-gui/assets/Inter-Regular.ttf`, `Inter-SemiBold.ttf` |
| [Phosphor Icons](https://phosphoricons.com) | MIT | `rust/crates/sr-gui/assets/Phosphor.ttf` |

The font files keep their own licence terms; the OFL and MIT texts are reproduced in the font
projects and must travel with any binary that embeds the fonts.

## Linked libraries with notice requirements

| Crate | Licence | Used for |
|---|---|---|
| [`tun-rs`](https://crates.io/crates/tun-rs) | Apache-2.0 | the `sr0` virtual adapter in VPN mode |
| [`ipstack`](https://crates.io/crates/ipstack) | Apache-2.0 | the user-space TCP/UDP stack in VPN mode |
| [`etherparse`](https://crates.io/crates/etherparse) | MIT OR Apache-2.0 | ICMP echo replies |

Apache-2.0 requires that its licence and NOTICE files are included with binary distributions of
software that links these crates. Release archives that include `src-vpn`/`sr` built with VPN
mode must ship `LICENSE-APACHE` and the upstream notices for `tun-rs`, `ipstack` and
`etherparse`.

## Other dependencies

All other Rust dependencies are declared in `rust/Cargo.lock`; `cargo metadata` lists their
licences. They are used unmodified under the terms recorded there.
