//! First-run card on Home: what Smart Routing does and whether it is ready.

use eframe::egui::{self, RichText, Ui};

use crate::icons;
use crate::jobs::{self, Job};
use crate::model::Model;
use crate::theme;
use crate::widgets::{card, muted, primary_button};

pub fn show(ui: &mut Ui, m: &mut Model, connections: usize) {
    if m.store.config.setup_done {
        return;
    }
    card(ui, |ui| {
        ui.label(
            RichText::new("Welcome to Smart Routing")
                .font(egui::FontId::new(17.0, theme::semibold())),
        );
        muted(ui, "It uses all your internet connections at once, so downloads and browsing get faster and one dropped connection does not stop you.");
        ui.add_space(4.0);
        step(
            ui,
            connections >= 2,
            &format!("Connect two or more networks (found {connections})"),
            "Wi-Fi, Ethernet, or a phone over USB.",
        );
        step(
            ui,
            m.backend.proxy_listen().is_some(),
            "Open the Proxy page and start it",
            "Point your browser at it to use every connection.",
        );
        step(
            ui,
            matches!(jobs::get(&m.speed), Job::Done(_)),
            "Optional: run a speed test",
            "It can set a fair share for each connection.",
        );
        if ui
            .add(primary_button(&format!("{}  Got it", icons::CHECK_CIRCLE)))
            .clicked()
        {
            m.store.config.setup_done = true;
            m.store.save();
        }
    });
}

fn step(ui: &mut Ui, done: bool, title: &str, help: &str) {
    ui.horizontal(|ui| {
        let (icon, color) = if done {
            (icons::CHECK_CIRCLE, theme::good())
        } else {
            (icons::PLUS, theme::muted())
        };
        ui.label(RichText::new(icon).size(15.0).color(color));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(title).strong());
            ui.label(RichText::new(help).small().color(theme::muted()));
        });
    });
}
