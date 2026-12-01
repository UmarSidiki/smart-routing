use eframe::egui::{self, RichText, Ui};
use sr_api::LinkSnapshot;
use sr_core::family::Family;

use super::title;
use crate::model::{Model, TOTAL};
use crate::theme;
use crate::view::{self, fmt_bytes, fmt_rate, Tone};
use crate::widgets::{
    big_number, card, chart, dot, muted, pill, segmented, status_badge, tinted_card, toggle,
    tone_color, Line,
};
use sr_core::allowance::Period;

const CARD_MIN_WIDTH: f32 = 330.0;

pub fn show(ui: &mut Ui, m: &mut Model) {
    title(ui, "Home", "All your connections at a glance.");
    let Some(snap) = &m.snapshot else {
        ui.label("Looking at your connections…");
        return;
    };
    let stats: Vec<LinkSnapshot> = snap.stats.iter().filter(|s| s.present).cloned().collect();
    let paused = snap.plan.paused.clone();
    let off = snap.plan.switched_off.clone();
    let warnings = snap.plan.warnings.clone();
    let head = view::headline(&stats, snap.error.as_deref(), snap.online);

    super::welcome::show(ui, m, stats.len());
    hero(ui, m, &stats, &head);
    for w in &warnings {
        ui.colored_label(theme::warn(), format!("{}  {w}", crate::icons::WARNING));
    }
    ui.add_space(4.0);
    ui.label(RichText::new("Connections").strong().size(15.0));

    let cols = ((ui.available_width() / CARD_MIN_WIDTH).floor() as usize).max(1);
    let width =
        (ui.available_width() - ui.spacing().item_spacing.x * (cols as f32 - 1.0)) / cols as f32;
    for row in stats.chunks(cols) {
        ui.horizontal_top(|ui| {
            for s in row {
                ui.vertical(|ui| {
                    ui.set_width(width);
                    let is_paused = paused.contains(&s.name);
                    let is_off = off.contains(&s.name);
                    link_card(ui, m, s, is_paused, is_off);
                });
            }
        });
    }
    if stats.is_empty() {
        muted(ui, "Nothing to show yet.");
    }
}

fn hero(ui: &mut Ui, m: &mut Model, stats: &[LinkSnapshot], head: &view::Headline) {
    tinted_card(ui, tone_color(head.tone), |ui| {
        ui.horizontal(|ui| {
            let icon = match head.tone {
                Tone::Good => crate::icons::CHECK_CIRCLE,
                Tone::Warn => crate::icons::WARNING,
                Tone::Bad => crate::icons::X_CIRCLE,
            };
            ui.label(RichText::new(icon).size(20.0).color(tone_color(head.tone)));
            ui.label(RichText::new(&head.title).font(egui::FontId::new(18.0, theme::semibold())));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mode = m.snapshot.as_ref().map_or(m.store.config.mode, |s| s.mode);
                let mut on = mode != sr_config::SharingMode::Off;
                if toggle(ui, &mut on).changed() {
                    let wanted = if on {
                        if mode == sr_config::SharingMode::Off {
                            sr_config::SharingMode::Vpn
                        } else {
                            mode
                        }
                    } else {
                        sr_config::SharingMode::Off
                    };
                    match m.backend.set_mode(wanted) {
                        Ok(()) => {
                            m.store.config.mode = wanted;
                            m.store.save();
                        }
                        Err(e) => m.store.message = Some(Err(e)),
                    }
                }
                muted(ui, format!("Sharing: {}", mode.label()));
            });
        });
        muted(ui, head.detail.clone());
        ui.add_space(6.0);
        let (down, up, moved, online) = stats.iter().fold((0.0, 0.0, 0, 0), |a, s| {
            (
                a.0 + s.rate_in,
                a.1 + s.rate_out,
                a.2 + s.bytes_in + s.bytes_out,
                a.3 + u32::from(s.state[Family::V4.idx()] == sr_core::scheduler::LinkState::Up),
            )
        });
        ui.horizontal(|ui| {
            big_number(ui, "DOWNLOAD", &fmt_rate(down), theme::accent());
            ui.add_space(24.0);
            big_number(ui, "UPLOAD", &fmt_rate(up), theme::good());
            ui.add_space(24.0);
            big_number(
                ui,
                "ONLINE",
                &format!("{online} of {}", stats.len()),
                theme::text(),
            );
            ui.add_space(24.0);
            big_number(ui, "MOVED", &fmt_bytes(moved), theme::text());
        });
        if let Some(s) = m.series(TOTAL) {
            let (d, u) = (
                s.down.iter().copied().collect::<Vec<f32>>(),
                s.up.iter().copied().collect::<Vec<f32>>(),
            );
            chart(
                ui,
                90.0,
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

fn link_card(ui: &mut Ui, m: &mut Model, s: &LinkSnapshot, paused: bool, off: bool) {
    let state = s.state[Family::V4.idx()];
    let tone = view::status_tone(state, paused, off);
    card(ui, |ui| {
        let color = s.color.as_deref().unwrap_or_else(|| kind_color(s));
        let title = s.display_name.as_deref().unwrap_or(&s.name);
        ui.horizontal(|ui| {
            dot(ui, theme::swatch(color));
            ui.label(RichText::new(title).size(14.5).strong());
            if title != s.name {
                muted(ui, &s.name);
            }
            if s.phone {
                pill(ui, "PHONE", theme::accent());
            }
            if s.cooling {
                pill(ui, "COOLING", theme::warn());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                status_badge(ui, tone, view::status_text(state, paused, off));
            });
        });
        muted(ui, addresses(m, &s.name));
        if let Some(a) = &s.allowance {
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{:.1} of {} GB this {}",
                    a.used as f64 / 1e9,
                    a.gb,
                    a.period.label()
                ));
                if a.blocked {
                    ui.colored_label(theme::bad(), "Data limit reached");
                }
            });
            let mut bar = egui::ProgressBar::new(a.fraction.min(1.0) as f32)
                .desired_height(6.0)
                .desired_width(ui.available_width());
            if a.fraction >= 1.0 {
                bar = bar.fill(theme::bad());
            } else if a.fraction >= 0.8 {
                bar = bar.fill(theme::warn());
            } else {
                bar = bar.fill(theme::accent());
            }
            ui.add(bar);
        }
        ui.horizontal(|ui| {
            big_number(ui, "DOWN", &fmt_rate(s.rate_in), theme::accent());
            ui.add_space(18.0);
            big_number(ui, "UP", &fmt_rate(s.rate_out), theme::good());
        });
        if let Some(h) = m.series(&s.name) {
            let (d, u) = (
                h.down.iter().copied().collect::<Vec<f32>>(),
                h.up.iter().copied().collect::<Vec<f32>>(),
            );
            chart(
                ui,
                60.0,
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
        controls(ui, m, s);
        muted(
            ui,
            format!(
                "{} open · {} served · {} failed · {} moved",
                s.active,
                s.total,
                s.failed,
                fmt_bytes(s.bytes_in + s.bytes_out)
            ),
        );
    });
}

fn addresses(m: &Model, name: &str) -> String {
    match m.interface(name) {
        Some(i) => {
            let ip = i.ipv4.first().map_or("no IPv4", String::as_str);
            match &i.gateway {
                Some(g) => format!("{ip} via {g}"),
                None => ip.to_owned(),
            }
        }
        None => m
            .store
            .config
            .proxies
            .iter()
            .find(|p| p.name == name)
            .map_or_else(String::new, |p| {
                p.addr.map_or_else(
                    || format!("phone proxy on {}", p.networks.join(", ")),
                    |a| format!("proxy at {a}"),
                )
            }),
    }
}

fn kind_color(s: &LinkSnapshot) -> &'static str {
    if s.phone {
        "amber"
    } else if s.wireless {
        "teal"
    } else {
        "steel"
    }
}

/// The connection editor in place: use, name, colour, share, cap and allowance. Every change
/// saves at once, so the service applies it on its next round.
fn controls(ui: &mut Ui, m: &mut Model, s: &LinkSnapshot) {
    let key = s.network.clone().unwrap_or_else(|| s.name.clone());
    let mut link = m.store.config.links.get(&key).cloned().unwrap_or_default();
    let mut save = false;
    ui.horizontal(|ui| {
        let mut on = link.in_use();
        if toggle(ui, &mut on).changed() {
            m.store.config.set_enabled(&key, on);
            save = true;
        }
        ui.label("Use this connection");
        ui.separator();
        ui.label("Name");
        let name = ui.add(
            egui::TextEdit::singleline(link.name.get_or_insert_with(String::new))
                .hint_text(&s.name)
                .desired_width(130.0),
        );
        if name.lost_focus() {
            if link.name.as_deref() == Some("") || link.name.as_deref() == Some(s.name.as_str()) {
                link.name = None;
            }
            save = true;
        }
        egui::ComboBox::from_id_salt(("color", &s.name))
            .selected_text(link.color.as_deref().unwrap_or(kind_color(s)))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(link.color.is_none(), "default")
                    .clicked()
                {
                    link.color = None;
                    save = true;
                }
                for color in sr_config::COLORS {
                    if ui
                        .selectable_label(link.color.as_deref() == Some(color), color)
                        .clicked()
                    {
                        link.color = Some(color.to_owned());
                        save = true;
                    }
                }
            });
    });
    ui.horizontal(|ui| {
        ui.label("Share");
        ui.add_enabled_ui(!m.store.config.auto_weights, |ui| {
            let options = [
                (0, "Off"),
                (1, "1×"),
                (2, "2×"),
                (3, "3×"),
                (4, "4×"),
                (5, "5×"),
            ];
            save |= segmented(ui, &mut link.share, &options);
        });
        if m.store.config.auto_weights {
            muted(ui, "Balance by measured speed is on");
        }
    });
    ui.horizontal(|ui| {
        ui.label("Speed cap");
        let r = ui.add(
            egui::DragValue::new(&mut link.limit_mbit)
                .range(0.0..=10_000.0)
                .custom_formatter(|v, _| {
                    if v == 0.0 {
                        "none".into()
                    } else {
                        format!("{v:.0} Mbit/s")
                    }
                }),
        );
        save |= r.drag_stopped() || (r.changed() && !r.dragged());
    });
    ui.horizontal(|ui| {
        ui.label("Allowance");
        let r = ui.add(
            egui::DragValue::new(&mut link.allowance_gb)
                .range(0.0..=10_000.0)
                .custom_formatter(|v, _| {
                    if v == 0.0 {
                        "none".into()
                    } else {
                        format!("{v:.0} GB")
                    }
                }),
        );
        save |= r.drag_stopped() || (r.changed() && !r.dragged());
        egui::ComboBox::from_id_salt(("period", &s.name))
            .selected_text(link.period.label())
            .show_ui(ui, |ui| {
                for period in [Period::Day, Period::Week, Period::Month] {
                    if ui
                        .selectable_label(link.period == period, period.label())
                        .clicked()
                    {
                        link.period = period;
                        save = true;
                    }
                }
            });
        if link.allowance_gb > 0.0 && ui.small_button("Reset usage").clicked() {
            if let Err(e) = m.backend.reset_usage(&key) {
                m.store.message = Some(Err(e));
            }
        }
    });
    if save {
        m.store.config.links.insert(key, link);
        m.store.save();
    }
}
