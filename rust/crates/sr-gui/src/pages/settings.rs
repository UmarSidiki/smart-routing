use eframe::egui::{self, RichText, Ui};
use sr_config::{Appearance, Ipv6};

use super::title;
use crate::model::Model;
use crate::theme;
use crate::widgets::{card, muted, primary_button, segmented, setting_row};

pub fn show(ui: &mut Ui, m: &mut Model) {
    title(ui, "Settings", "How Smart Routing shares your connections.");
    card(ui, |ui| {
        let c = &mut m.store.config;
        setting_row(
            ui,
            &mut c.auto_weights,
            "Balance by measured speed",
            "Give faster connections a bigger share by measuring them. Off: use the shares you set.",
        );
        setting_row(
            ui,
            &mut c.game_mode,
            "Game mode",
            "Keep each game's UDP traffic on one connection so it does not jump between links.",
        );
        setting_row(
            ui,
            &mut c.phone_cooling,
            "Let a tethered phone cool down",
            "Rest a phone link after long heavy use so it does not overheat.",
        );
        setting_row(
            ui,
            &mut c.notifications,
            "Desktop alerts",
            "Tell me when a connection drops, comes back or needs to cool down.",
        );
        ui.horizontal(|ui| {
            ui.label("Appearance");
            segmented(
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
            segmented(
                ui,
                &mut c.ipv6,
                &[(Ipv6::Auto, "Auto"), (Ipv6::On, "On"), (Ipv6::Off, "Off")],
            );
            muted(ui, "Auto uses IPv6 only when every link has it.");
        });
        ui.horizontal(|ui| {
            ui.label("Phone cool-down above");
            ui.add(
                egui::DragValue::new(&mut c.cool_mbit)
                    .range(1.0..=1000.0)
                    .suffix(" Mbit/s"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Proxy address");
            ui.add(egui::TextEdit::singleline(&mut c.proxy_listen).desired_width(180.0));
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add(primary_button("Save")).clicked() {
                m.store.save();
            }
            match &m.store.message {
                Some(Ok(t)) => ui.colored_label(theme::good(), t),
                Some(Err(t)) => ui.colored_label(theme::bad(), t),
                None => ui.label(
                    RichText::new(format!("File: {}", m.store.path().display()))
                        .color(theme::muted()),
                ),
            };
        });
    });
    card(ui, |ui| {
        ui.label(RichText::new("About").size(15.0).strong());
        muted(ui, format!("Smart Routing {}", env!("CARGO_PKG_VERSION")));
        muted(
            ui,
            "This window shows live status and edits the config. On Linux the background service (sudo sr install) bonds connections with kernel routes; the proxy works everywhere.",
        );
    });
}
