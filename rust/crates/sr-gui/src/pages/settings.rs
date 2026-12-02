//! Settings in three groups, labels in one column and controls in the next. Every change saves
//! at once; the line at the bottom says whether it worked.

use eframe::egui::{self, RichText, Ui};
use sr_config::{Appearance, Ipv6, SharingMode};

use super::title;
use crate::icons;
use crate::model::Model;
use crate::theme;
use crate::widgets::{muted, section, segmented, toggle};

/// Every section's labels share this width, so the controls line up down the whole page.
const LABEL: f32 = 210.0;

/// One labelled row of a settings grid, with a line of help under the control.
fn row(ui: &mut Ui, label: &str, help: &str, control: impl FnOnce(&mut Ui) -> bool) -> bool {
    ui.allocate_ui_with_layout(
        egui::vec2(LABEL, 0.0),
        egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
        |ui| {
            ui.set_width(LABEL);
            ui.label(RichText::new(label).strong());
        },
    );
    let changed = ui
        .vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let changed = control(ui);
            ui.label(RichText::new(help).small().color(theme::muted()));
            changed
        })
        .inner;
    ui.end_row();
    changed
}

fn grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui) -> bool) -> bool {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([20.0, 16.0])
        .show(ui, add)
        .inner
}

pub fn show(ui: &mut Ui, m: &mut Model) {
    title(ui, "Settings", "How Smart Routing shares your connections.");
    let mut save = false;
    let mut mode = m.mode();
    section(ui, "Sharing", None, |ui| {
        let c = &mut m.store.config;
        save |= grid(ui, "settings-sharing", |ui| {
            let mut changed = row(
                ui,
                "How to share",
                "VPN mode sends every app through Smart Routing (Linux). Route mode lets the kernel spread connections; it is lighter but has no app rules or speed caps. The local proxy works in every mode.",
                |ui| {
                    segmented(
                        ui,
                        &mut mode,
                        &[
                            (SharingMode::Off, "Off"),
                            (SharingMode::Route, "Route mode"),
                            (SharingMode::Vpn, "VPN mode"),
                        ],
                    );
                    false
                },
            );
            changed |= row(
                ui,
                "Balance by measured speed",
                "Faster connections get more new connections, measured as you use them. Off: the shares you set on each connection decide.",
                |ui| toggle(ui, &mut c.auto_weights).changed(),
            );
            changed |= row(
                ui,
                "IPv6",
                "Auto uses IPv6 only when every connection has it, so apps do not all crowd onto one.",
                |ui| {
                    segmented(
                        ui,
                        &mut c.ipv6,
                        &[(Ipv6::Auto, "Auto"), (Ipv6::On, "On"), (Ipv6::Off, "Off")],
                    )
                },
            );
            changed |= row(
                ui,
                "Game mode",
                "While a game or call is running on one connection, new connections use the others. Needs VPN mode.",
                |ui| toggle(ui, &mut c.game_mode).changed(),
            );
            changed
        });
    });
    section(ui, "Phones", None, |ui| {
        let c = &mut m.store.config;
        save |= grid(ui, "settings-phones", |ui| {
            let mut changed = row(
                ui,
                "Let a phone cool down",
                "After long heavy use, a phone is held to a lower speed until it has rested.",
                |ui| toggle(ui, &mut c.phone_cooling).changed(),
            );
            changed |= row(
                ui,
                "Cool-down speed",
                "The speed a resting phone is held to.",
                |ui| {
                    let r = ui.add_enabled(
                        c.phone_cooling,
                        egui::DragValue::new(&mut c.cool_mbit)
                            .range(1.0..=1000.0)
                            .suffix(" Mbit/s"),
                    );
                    r.drag_stopped() || (r.changed() && !r.dragged())
                },
            );
            changed
        });
    });
    section(ui, "Window", None, |ui| {
        let c = &mut m.store.config;
        save |= grid(ui, "settings-window", |ui| {
            let mut changed = row(ui, "Appearance", "Auto follows your desktop.", |ui| {
                segmented(
                    ui,
                    &mut c.appearance,
                    &[
                        (Appearance::Auto, "Auto"),
                        (Appearance::Light, "Light"),
                        (Appearance::Dark, "Dark"),
                    ],
                )
            });
            changed |= row(
                ui,
                "Desktop alerts",
                "Tell me when a connection drops, comes back, needs to cool down or reaches its data allowance.",
                |ui| toggle(ui, &mut c.notifications).changed(),
            );
            changed
        });
        ui.add_space(4.0);
        match &m.store.message {
            Some(Ok(t)) => {
                ui.label(RichText::new(format!("{}  {t}", icons::CHECK)).color(theme::good()));
            }
            Some(Err(t)) => {
                ui.label(RichText::new(format!("{}  {t}", icons::X_CIRCLE)).color(theme::bad()));
            }
            None => muted(ui, "Changes save at once."),
        }
    });
    section(ui, "About", None, |ui| {
        muted(ui, format!("Window {}", env!("CARGO_PKG_VERSION")));
        match &m.snapshot {
            Some(s) if s.service => muted(ui, format!("Background service {}", s.version)),
            Some(_) => muted(
                ui,
                "No background service: the window runs the local proxy itself. Install the service (sudo sr install) for route mode and VPN mode.",
            ),
            None => muted(ui, "Looking for the background service…"),
        }
    });
    if mode != m.mode() {
        m.set_mode(mode);
    } else if save {
        m.store.save();
    }
}
