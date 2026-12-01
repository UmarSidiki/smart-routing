use eframe::egui::{self, RichText, Ui};
use sr_api::LinkSnapshot;
use sr_core::family::Family;

use super::title;
use crate::model::{Model, TOTAL};
use crate::theme;
use crate::view::{self, fmt_bytes, fmt_rate, Tone};
use crate::widgets::{
    big_number, card, chart, muted, pill, segmented, status_badge, tinted_card, tone_color, Line,
};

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
    let head = view::headline(&stats, snap.error.as_deref());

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

fn hero(ui: &mut Ui, m: &Model, stats: &[LinkSnapshot], head: &view::Headline) {
    tinted_card(ui, tone_color(head.tone), |ui| {
        ui.horizontal(|ui| {
            let icon = match head.tone {
                Tone::Good => crate::icons::CHECK_CIRCLE,
                Tone::Warn => crate::icons::WARNING,
                Tone::Bad => crate::icons::X_CIRCLE,
            };
            ui.label(RichText::new(icon).size(20.0).color(tone_color(head.tone)));
            ui.label(RichText::new(&head.title).font(egui::FontId::new(18.0, theme::semibold())));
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
        ui.horizontal(|ui| {
            ui.label(RichText::new(&s.name).size(14.5).strong());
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
        controls(ui, m, &s.name);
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

/// Share slider (0 turns the link off) and speed cap; saved as soon as the person lets go.
fn controls(ui: &mut Ui, m: &mut Model, name: &str) {
    let Some(link) = m.store.config.links.get_mut(name) else {
        return;
    };
    let mut save = false;
    ui.horizontal(|ui| {
        ui.label("Share");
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
    if save {
        m.store.save();
    }
}
