pub mod activity;
pub mod apps;
pub mod banner;
pub mod health;
pub mod home;
pub mod proxy;
pub mod settings;
pub mod speed;
pub mod welcome;

use eframe::egui::{self, RichText, Ui};

use crate::theme;

/// Page title with a one-line explanation under it.
pub fn title(ui: &mut Ui, heading: &str, sub: &str) {
    ui.label(RichText::new(heading).font(egui::FontId::new(26.0, theme::semibold())));
    ui.label(RichText::new(sub).size(14.5).color(theme::muted()));
    ui.add_space(14.0);
}
