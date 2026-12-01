use eframe::egui::{RichText, Ui};

use super::title;
use crate::events::Kind;
use crate::icons;
use crate::jobs::{self, Job};
use crate::model::Model;
use crate::theme;
use crate::widgets::{card, muted};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Problems,
    Phone,
}

#[derive(Default)]
pub struct State {
    filter: Filter,
}

pub fn show(ui: &mut Ui, m: &mut Model, st: &mut State) {
    title(
        ui,
        "Activity",
        "What changed while Smart Routing was running.",
    );
    ui.horizontal(|ui| {
        for (filter, label) in [
            (Filter::All, "All"),
            (Filter::Problems, "Problems"),
            (Filter::Phone, "Phone"),
        ] {
            if ui.selectable_label(st.filter == filter, label).clicked() {
                st.filter = filter;
            }
        }
    });
    card(ui, |ui| {
        let shown: Vec<_> = m
            .feed
            .events
            .iter()
            .rev()
            .filter(|e| match st.filter {
                Filter::All => true,
                Filter::Problems => matches!(e.kind, Kind::Warn | Kind::Bad),
                Filter::Phone => {
                    let t = e.text.to_lowercase();
                    t.contains("phone") || t.contains("cool")
                }
            })
            .collect();
        if shown.is_empty() {
            muted(
                ui,
                "Nothing yet. Connections dropping, returning or cooling down show up here.",
            );
        }
        for e in shown {
            let (icon, color) = match e.kind {
                Kind::Info => (icons::PLUS, theme::accent()),
                Kind::Good => (icons::CHECK_CIRCLE, theme::good()),
                Kind::Warn => (icons::WARNING, theme::warn()),
                Kind::Bad => (icons::X_CIRCLE, theme::bad()),
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(&e.at).monospace().color(theme::muted()));
                ui.label(RichText::new(icon).color(color));
                ui.label(&e.text);
            });
        }
    });
    if let Job::Done(h) = jobs::get(&m.health) {
        if !h.log.trim().is_empty() {
            card(ui, |ui| {
                ui.label(RichText::new("Background service log").strong());
                ui.label(
                    RichText::new(h.log.trim())
                        .monospace()
                        .small()
                        .color(theme::muted()),
                );
            });
        }
    }
}
