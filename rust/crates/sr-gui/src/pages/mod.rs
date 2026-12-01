pub mod download;
pub mod home;
pub mod proxy;
pub mod settings;

use eframe::egui::{RichText, Ui};

use crate::theme;

/// Page title with a one-line explanation under it.
pub fn title(ui: &mut Ui, heading: &str, sub: &str) {
    ui.label(RichText::new(heading).heading().strong());
    ui.label(RichText::new(sub).color(theme::MUTED));
    ui.add_space(6.0);
}
