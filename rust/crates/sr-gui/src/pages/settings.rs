use eframe::egui::{self, RichText, Ui};
use sr_config::{Appearance, Ipv6, SharingMode};

use super::title;
use crate::model::Model;
use crate::theme;
use crate::widgets::{card, muted, segmented, setting_row};

pub fn show(ui: &mut Ui, m: &mut Model) {
    title(ui, "Settings", "How Smart Routing shares your connections.");
    let mut save = false;
    card(ui, |ui| {
        let c = &mut m.store.config;
        save |= setting_row(
            ui,
            &mut c.auto_weights,
            "Balance by measured speed",
            "Give faster connections a bigger share by measuring them. Off: use the shares you set.",
        );
        save |= setting_row(
            ui,
            &mut c.game_mode,
            "Game mode",
            "Keep each game's UDP traffic on one connection so it does not jump between links.",
        );
        save |= setting_row(
            ui,
            &mut c.phone_cooling,
            "Let a tethered phone cool down",
            "Rest a phone link after long heavy use so it does not overheat.",
        );
        save |= setting_row(
            ui,
            &mut c.notifications,
            "Desktop alerts",
            "Tell me when a connection drops, comes back or needs to cool down.",
        );
        ui.horizontal(|ui| {
            ui.label("Appearance");
            save |= segmented(
                ui,
                &mut c.appearance,
                &[
                    (Appearance::Auto, "Auto"),
                    (Appearance::Light, "Light"),
                    (Appearance::Dark, "Dark"),
                ],
            );
            muted(ui, "Auto follows your desktop.");
        });
        ui.horizontal(|ui| {
            ui.label("IPv6");
            save |= segmented(
                ui,
                &mut c.ipv6,
                &[(Ipv6::Auto, "Auto"), (Ipv6::On, "On"), (Ipv6::Off, "Off")],
            );
            muted(ui, "Auto uses IPv6 only when every link has it.");
        });
        ui.horizontal(|ui| {
            ui.label("Sharing");
            save |= segmented(
                ui,
                &mut c.mode,
                &[
                    (SharingMode::Off, "Off"),
                    (SharingMode::Route, "Route mode"),
                    (SharingMode::Vpn, "VPN mode"),
                ],
            );
            muted(ui, "VPN mode is Linux-only; the proxy works everywhere.");
        });
        ui.horizontal(|ui| {
            ui.label("Phone cool-down above");
            let r = ui.add(
                egui::DragValue::new(&mut c.cool_mbit)
                    .range(1.0..=1000.0)
                    .suffix(" Mbit/s"),
            );
            save |= r.drag_stopped() || (r.changed() && !r.dragged());
        });
        ui.separator();
        match &m.store.message {
            Some(Ok(t)) => {
                ui.colored_label(theme::good(), t);
            }
            Some(Err(t)) => {
                ui.colored_label(theme::bad(), t);
            }
            None => muted(ui, "Changes save at once."),
        }
    });
    card(ui, |ui| {
        ui.label(RichText::new("About").size(15.0).strong());
        muted(ui, format!("Window {}", env!("CARGO_PKG_VERSION")));
        match &m.snapshot {
            Some(s) if s.service => muted(ui, format!("Background service {}", s.version)),
            Some(_) => muted(
                ui,
                "No background service: the window runs the proxy itself.",
            ),
            None => muted(ui, "Looking for the background service…"),
        }
        if let Some(s) = &m.snapshot {
            muted(ui, format!("Sharing: {}", s.mode.label()));
        }
        muted(
            ui,
            "The background service (sudo sr install) owns the routes and settings; the local proxy works everywhere.",
        );
    });
    if save {
        m.store.save();
    }
}
