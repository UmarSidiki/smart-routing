//! Home: whether sharing is on and how fast it goes, then every connection with its controls.

use eframe::egui::{self, RichText, Ui};
use sr_api::{LinkSnapshot, Snapshot};
use sr_config::{LinkConfig, SharingMode};
use sr_core::allowance::Period;
use sr_core::family::Family;
use sr_core::scheduler::LinkState;

use super::title;
use crate::icons;
use crate::model::{Model, TOTAL};
use crate::theme;
use crate::view::{self, fmt_bytes, fmt_rate, Tone};
use crate::widgets::{
    big_number, card, chart, grid, muted, primary_button, secondary_button, segmented, tinted_card,
    toggle, tone_color, Line,
};

#[derive(Default)]
pub struct State {
    editing: Option<Editing>,
}

/// A working copy of one connection's settings while its editor is open.
struct Editing {
    key: String,
    adapter: String,
    name: String,
    link: LinkConfig,
    /// The Share choice: 0 is Auto (balance by measured speed), else 1× to 5×.
    share: u8,
}

pub fn show(ui: &mut Ui, m: &mut Model, st: &mut State) {
    title(
        ui,
        "Home",
        "Whether sharing is on, how fast it goes, and every connection.",
    );
    let Some(snap) = m.snapshot.clone() else {
        muted(ui, "Looking at your connections…");
        return;
    };
    let stats: Vec<LinkSnapshot> = snap.stats.iter().filter(|s| s.present).cloned().collect();
    super::welcome::show(ui, m, stats.len());
    hero(ui, m, &snap, &stats);
    for warning in &snap.plan.warnings {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(icons::INFO).color(theme::warn()));
            ui.label(RichText::new(warning).color(theme::warn()));
        });
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Connections").font(egui::FontId::new(16.5, theme::semibold())));
        muted(ui, stats.len().to_string());
    });
    if stats.is_empty() {
        card(ui, |ui| {
            muted(
                ui,
                "No connection yet. Plug in Ethernet, join Wi-Fi or connect a phone.",
            );
        });
    }
    let (paused, off) = (snap.paused(), snap.switched_off());
    grid(ui, &stats, 340.0, 3, |ui, s| {
        connection(
            ui,
            m,
            st,
            s,
            paused.contains(&s.name),
            off.contains(&s.name),
        );
    });
    editor(ui, m, st);
}

fn hero(ui: &mut Ui, m: &mut Model, snap: &Snapshot, stats: &[LinkSnapshot]) {
    let head = view::headline(stats, snap.error.as_deref(), snap.online);
    let mode = m.mode();
    tinted_card(ui, tone_color(head.tone), |ui| {
        let narrow = ui.available_width() < 600.0;
        let mut wanted = mode;
        let status = |ui: &mut Ui| {
            ui.horizontal(|ui| {
                let icon = match head.tone {
                    Tone::Good => icons::CHECK_CIRCLE,
                    Tone::Warn => icons::WARNING,
                    Tone::Bad => icons::X_CIRCLE,
                };
                ui.label(RichText::new(icon).size(24.0).color(tone_color(head.tone)));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(&head.title).font(egui::FontId::new(19.0, theme::semibold())),
                    );
                    ui.label(RichText::new(&head.detail).color(theme::muted()));
                });
            });
        };
        let switch = |ui: &mut Ui, wanted: &mut SharingMode| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new("Sharing").small().color(theme::muted()));
                segmented(
                    ui,
                    wanted,
                    &[
                        (SharingMode::Off, "Off"),
                        (SharingMode::Route, "Route mode"),
                        (SharingMode::Vpn, "VPN mode"),
                    ],
                );
            });
        };
        if narrow {
            status(ui);
            switch(ui, &mut wanted);
        } else {
            ui.horizontal(|ui| {
                status(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    switch(ui, &mut wanted);
                });
            });
        }
        ui.label(RichText::new(mode_help(mode)).small().color(theme::muted()));
        egui::CollapsingHeader::new(
            RichText::new("Why is one download not faster?").small(),
        )
        .id_salt("one-download")
        .show(ui, |ui| {
            muted(
                ui,
                "One download is one connection, and one connection always uses one link: splitting it would need a server in the middle. Many downloads, pages and apps at once use every link.",
            );
            muted(
                ui,
                "In Chrome, Edge or Brave, open chrome://flags/#enable-parallel-downloading (edge:// or brave://), enable it and relaunch: a big download then opens several connections, and VPN mode spreads them. For any file, `sr download URL` fetches it over every link.",
            );
        });
        if wanted != mode {
            m.set_mode(wanted);
        }
        ui.add_space(6.0);
        let (down, up) = snap.totals();
        let online = stats
            .iter()
            .filter(|s| s.state[Family::V4.idx()] == LinkState::Up)
            .count();
        let moved: u64 = stats.iter().map(|s| s.bytes_in + s.bytes_out).sum();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 30.0;
            big_number(ui, "DOWNLOAD", &fmt_rate(down), theme::accent());
            big_number(ui, "UPLOAD", &fmt_rate(up), theme::good());
            big_number(
                ui,
                "ONLINE",
                &format!("{online} of {}", stats.len()),
                theme::text(),
            );
            big_number(ui, "MOVED", &fmt_bytes(moved), theme::text());
        });
        if let Some(s) = m.series(TOTAL) {
            let (d, u): (Vec<f32>, Vec<f32>) = (
                s.down.iter().copied().collect(),
                s.up.iter().copied().collect(),
            );
            chart(
                ui,
                88.0,
                &[
                    Line {
                        label: "Download",
                        values: &d,
                        color: theme::accent(),
                    },
                    Line {
                        label: "Upload",
                        values: &u,
                        color: theme::good(),
                    },
                ],
            );
        }
    });
}

fn mode_help(mode: SharingMode) -> &'static str {
    match mode {
        SharingMode::Off => {
            "Off: your computer uses one connection as usual. The local proxy still works."
        }
        SharingMode::Route => {
            "Route mode: the kernel spreads connections. Lightest, but no app rules or speed caps."
        }
        SharingMode::Vpn => {
            "VPN mode: every app goes through Smart Routing on this computer, with no outside server."
        }
    }
}

/// The proxy that keeps this connection for itself, if any. (A proxy is never kept for itself.)
fn kept_for<'a>(m: &'a Model, s: &LinkSnapshot) -> Option<&'a str> {
    if is_proxy(m, s) {
        return None;
    }
    m.store
        .config
        .proxies
        .iter()
        .find(|p| {
            p.networks
                .iter()
                .any(|n| *n == s.name || s.network.as_deref() == Some(n.as_str()))
        })
        .map(|p| p.name.as_str())
}

fn is_proxy(m: &Model, s: &LinkSnapshot) -> bool {
    m.store.config.proxies.iter().any(|p| p.name == s.name)
}

fn kind(m: &Model, s: &LinkSnapshot) -> (&'static str, &'static str) {
    if is_proxy(m, s) {
        (icons::BROADCAST, "Phone proxy")
    } else if s.name.starts_with("bnep") {
        (icons::BLUETOOTH, "Bluetooth")
    } else if s.phone {
        (icons::DEVICE_MOBILE, "Phone (USB)")
    } else if s.wireless {
        (icons::WIFI_HIGH, "Wi-Fi")
    } else {
        (icons::NETWORK, "Cable")
    }
}

/// A connection's own name and colour, as Home shows them.
pub fn name_and_color(m: &Model, s: &LinkSnapshot) -> (String, egui::Color32) {
    (
        s.display_name.clone().unwrap_or_else(|| s.name.clone()),
        theme::swatch(s.color.as_deref().unwrap_or(default_color(m, s))),
    )
}

fn default_color(m: &Model, s: &LinkSnapshot) -> &'static str {
    if s.phone || is_proxy(m, s) {
        "amber"
    } else if s.wireless {
        "teal"
    } else {
        "steel"
    }
}

/// What to say about a connection, and how it should look. Colour never stands alone.
fn status(m: &Model, s: &LinkSnapshot, paused: bool, off: bool) -> (String, Option<Tone>) {
    if let Some(proxy) = kept_for(m, s) {
        return (format!("Kept for {proxy}"), None);
    }
    if s.allowance.as_ref().is_some_and(|a| a.blocked) {
        return ("Data limit reached".into(), Some(Tone::Bad));
    }
    if s.cooling && !off {
        return ("Resting to cool down".into(), Some(Tone::Warn));
    }
    let state = s.state[Family::V4.idx()];
    (
        view::status_text(state, paused, off).to_owned(),
        view::status_tone(state, paused, off),
    )
}

fn in_use(m: &Model, s: &LinkSnapshot) -> bool {
    m.store
        .config
        .link_for(s.network.as_deref(), &s.name)
        .is_none_or(LinkConfig::in_use)
}

fn key_of(s: &LinkSnapshot) -> String {
    s.network.clone().unwrap_or_else(|| s.name.clone())
}

fn connection(
    ui: &mut Ui,
    m: &mut Model,
    st: &mut State,
    s: &LinkSnapshot,
    paused: bool,
    off: bool,
) {
    let (icon, kind_word) = kind(m, s);
    let color = theme::swatch(s.color.as_deref().unwrap_or(default_color(m, s)));
    let name = s.display_name.clone().unwrap_or_else(|| s.name.clone());
    let (word, tone) = status(m, s, paused, off);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon).size(20.0).color(color));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(
                    egui::Label::new(
                        RichText::new(&name).font(egui::FontId::new(15.0, theme::semibold())),
                    )
                    .truncate(),
                );
                let sub = if name == s.name {
                    kind_word.to_owned()
                } else {
                    format!("{kind_word} · {}", s.name)
                };
                ui.add(
                    egui::Label::new(RichText::new(sub).small().color(theme::muted())).truncate(),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut on = in_use(m, s);
                let r = toggle(ui, &mut on).on_hover_text(if on {
                    "Used for sharing. Click to leave it out."
                } else {
                    "Left out of sharing. Click to use it."
                });
                if r.changed() {
                    m.store.config.set_enabled(&key_of(s), on);
                    m.store.save();
                }
            });
        });
        let (status_icon, status_color) = match tone {
            Some(Tone::Good) => (icons::CHECK_CIRCLE, theme::good()),
            Some(Tone::Warn) => (icons::WARNING, theme::warn()),
            Some(Tone::Bad) => (icons::X_CIRCLE, theme::bad()),
            None => (icons::INFO, theme::muted()),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(status_icon).color(status_color));
            ui.label(RichText::new(word).color(status_color));
        });
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{}  {}", icons::ARROW_DOWN, fmt_rate(s.rate_in)))
                    .font(egui::FontId::new(15.0, theme::semibold()))
                    .color(theme::accent()),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("{}  {}", icons::ARROW_UP, fmt_rate(s.rate_out)))
                    .font(egui::FontId::new(15.0, theme::semibold()))
                    .color(theme::good()),
            );
        });
        if let Some(h) = m.series(&s.name) {
            let d: Vec<f32> = h.down.iter().copied().collect();
            chart(
                ui,
                44.0,
                &[Line {
                    label: "Download",
                    values: &d,
                    color,
                }],
            );
        }
        if let Some(a) = &s.allowance {
            let used = (a.used as f64 / 1e8).floor() / 10.0;
            ui.label(
                RichText::new(format!(
                    "{used:.1} of {} GB this {}",
                    a.gb,
                    a.period.label()
                ))
                .small(),
            );
            let fill = if a.fraction >= 1.0 {
                theme::bad()
            } else if a.fraction >= 0.8 {
                theme::warn()
            } else {
                color
            };
            ui.add(
                egui::ProgressBar::new(a.fraction.min(1.0) as f32)
                    .desired_height(6.0)
                    .fill(fill),
            );
        }
        ui.horizontal(|ui| {
            if ui
                .add(secondary_button(&format!("{}  Edit", icons::PENCIL_SIMPLE)))
                .clicked()
            {
                let key = key_of(s);
                let link = m
                    .store
                    .config
                    .link_for(s.network.as_deref(), &s.name)
                    .cloned()
                    .unwrap_or_default();
                let share = if m.store.config.auto_weights {
                    0
                } else {
                    link.share.clamp(1, 5) as u8
                };
                st.editing = Some(Editing {
                    name: link.name.clone().unwrap_or_default(),
                    adapter: s.name.clone(),
                    key,
                    link,
                    share,
                });
            }
            muted(
                ui,
                format!(
                    "{} open · {}",
                    s.active,
                    fmt_bytes(s.bytes_in + s.bytes_out)
                ),
            );
        });
    });
}

/// The editor for one connection. Changes are kept until Save; Cancel, Escape or a click
/// outside leaves everything as it was.
fn editor(ui: &mut Ui, m: &mut Model, st: &mut State) {
    let Some(ed) = st.editing.as_mut() else {
        return;
    };
    let auto = m.store.config.auto_weights;
    let route = m.mode() == SharingMode::Route;
    let mut close = false;
    let mut save = false;
    let modal = egui::Modal::new(egui::Id::unique("edit-connection")).show(ui.ctx(), |ui| {
        ui.set_width(440.0);
        ui.label(RichText::new("Edit connection").font(egui::FontId::new(18.0, theme::semibold())));
        muted(ui, follows(&ed.key, &ed.adapter));
        ui.add_space(10.0);
        egui::Grid::new("edit-connection-grid")
            .num_columns(2)
            .spacing([16.0, 12.0])
            .show(ui, |ui| {
                ui.label("Name");
                ui.add(
                    egui::TextEdit::singleline(&mut ed.name)
                        .hint_text(&ed.adapter)
                        .char_limit(40)
                        .desired_width(250.0),
                );
                ui.end_row();

                ui.label("Colour");
                swatches(ui, &mut ed.link.color);
                ui.end_row();

                ui.label("Use");
                ui.horizontal(|ui| {
                    toggle(ui, &mut ed.link.enabled);
                    muted(
                        ui,
                        if ed.link.enabled {
                            "Shared"
                        } else {
                            "Left out"
                        },
                    );
                });
                ui.end_row();

                ui.label("Share");
                ui.vertical(|ui| {
                    segmented(
                        ui,
                        &mut ed.share,
                        &[
                            (0, "Auto"),
                            (1, "1×"),
                            (2, "2×"),
                            (3, "3×"),
                            (4, "4×"),
                            (5, "5×"),
                        ],
                    );
                    let note = share_note(ed.share, auto);
                    ui.add(
                        egui::Label::new(RichText::new(note).small().color(theme::muted())).wrap(),
                    );
                });
                ui.end_row();

                ui.label("Speed cap");
                ui.vertical(|ui| {
                    ui.add_enabled_ui(!route, |ui| {
                        ui.add(
                            egui::DragValue::new(&mut ed.link.limit_mbit)
                                .range(0.0..=10_000.0)
                                .speed(1.0)
                                .custom_formatter(|v, _| {
                                    if v == 0.0 {
                                        "No cap".into()
                                    } else {
                                        format!("{v:.0} Mbit/s")
                                    }
                                }),
                        );
                    });
                    if route {
                        ui.label(
                            RichText::new("Speed caps need VPN mode.")
                                .small()
                                .color(theme::muted()),
                        );
                    }
                });
                ui.end_row();

                ui.label("Data allowance");
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut ed.link.allowance_gb)
                                .range(0.0..=10_000.0)
                                .speed(0.5)
                                .custom_formatter(|v, _| {
                                    if v == 0.0 {
                                        "None".into()
                                    } else {
                                        format!("{v:.0} GB")
                                    }
                                }),
                        );
                        segmented(
                            ui,
                            &mut ed.link.period,
                            &[
                                (Period::Day, "Day"),
                                (Period::Week, "Week"),
                                (Period::Month, "Month"),
                            ],
                        );
                    });
                    if ed.link.allowance_gb > 0.0 && ui.small_button("Reset data usage").clicked() {
                        if let Err(e) = m.backend.reset_usage(&ed.key) {
                            m.store.message = Some(Err(e));
                        }
                    }
                });
                ui.end_row();
            });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.add(primary_button("Save")).clicked() {
                save = true;
                close = true;
            }
            if ui.add(secondary_button("Cancel")).clicked() {
                close = true;
            }
        });
    });
    if modal.should_close() {
        close = true;
    }
    if save {
        let name = ed.name.trim();
        ed.link.name = (!name.is_empty() && name != ed.adapter).then(|| name.to_owned());
        // Auto and shares are one choice for all connections: picking a share here switches
        // balancing to shares, and Auto switches it back.
        if ed.share == 0 {
            m.store.config.auto_weights = true;
        } else {
            ed.link.share = u32::from(ed.share);
            m.store.config.auto_weights = false;
        }
        m.store.config.links.insert(ed.key.clone(), ed.link.clone());
        m.store.save();
    }
    if close {
        st.editing = None;
    }
}

/// What the Share choice does, given whether balancing follows measured speed now.
fn share_note(choice: u8, auto_now: bool) -> &'static str {
    match (choice, auto_now) {
        (0, _) => "Auto: faster connections get more, measured as you use them. Applies to every connection.",
        (_, true) => "Saving switches every connection from Auto to the shares you set.",
        (_, false) => "A 2× connection gets twice as many new connections as a 1× one.",
    }
}

/// Where these settings live, in words: they follow the network, not the adapter.
fn follows(key: &str, adapter: &str) -> String {
    if key.starts_with("usb:") {
        "Saved for this phone, whichever USB port it uses.".into()
    } else if key != adapter {
        format!("Saved for the network {key}, whichever adapter joins it.")
    } else {
        format!("Saved for the adapter {adapter}.")
    }
}

/// Pick one of the eight colours, or the kind's default.
fn swatches(ui: &mut Ui, chosen: &mut Option<String>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if ui
            .selectable_label(chosen.is_none(), "Auto")
            .on_hover_text("The colour for this kind of connection")
            .clicked()
        {
            *chosen = None;
        }
        for name in sr_config::COLORS {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
            let selected = chosen.as_deref() == Some(name);
            let painter = ui.painter();
            painter.circle_filled(rect.center(), 8.0, theme::swatch(name));
            if selected || resp.hovered() {
                painter.circle_stroke(
                    rect.center(),
                    10.5,
                    egui::Stroke::new(
                        2.0,
                        if selected {
                            theme::text()
                        } else {
                            theme::border()
                        },
                    ),
                );
            }
            if resp.on_hover_text(name).clicked() {
                *chosen = Some(name.to_owned());
            }
        }
    });
}
