use std::path::PathBuf;

use eframe::egui;
use sr_config::{Config, Ipv6};

/// Editable copy of the config file; the engine re-reads the file every round, so Save is enough.
pub struct Settings {
    config: Config,
    path: PathBuf,
    message: String,
}

impl Settings {
    pub fn load() -> Self {
        let path = sr_config::default_path();
        let (config, message) = match Config::load(&path) {
            Ok(c) => (c, String::new()),
            Err(e) => (Config::default(), format!("{e}; showing defaults")),
        };
        Self {
            config,
            path,
            message,
        }
    }

    /// Make sure every connection the app currently sees has a row to edit.
    pub fn show(&mut self, ui: &mut egui::Ui, links: &[String]) {
        for name in links {
            self.config.links.entry(name.clone()).or_default();
        }
        ui.checkbox(&mut self.config.auto_weights, "Balance by measured speed");
        ui.checkbox(
            &mut self.config.game_mode,
            "Game mode (keep UDP on one connection)",
        );
        ui.checkbox(
            &mut self.config.phone_cooling,
            "Let a tethered phone cool down",
        );
        egui::ComboBox::from_label("IPv6")
            .selected_text(format!("{:?}", self.config.ipv6))
            .show_ui(ui, |ui| {
                for v in [Ipv6::Auto, Ipv6::On, Ipv6::Off] {
                    ui.selectable_value(&mut self.config.ipv6, v, format!("{v:?}"));
                }
            });
        egui::Grid::new("link-settings")
            .num_columns(3)
            .show(ui, |ui| {
                ui.strong("Connection");
                ui.strong("Share (0 = off)");
                ui.strong("Speed cap (Mbit/s, 0 = none)");
                ui.end_row();
                for (name, link) in &mut self.config.links {
                    ui.label(name);
                    ui.add(egui::DragValue::new(&mut link.share).range(0..=100));
                    ui.add(egui::DragValue::new(&mut link.limit_mbit).range(0.0..=10_000.0));
                    ui.end_row();
                }
            });
        if ui.button("Save").clicked() {
            self.message = match self.config.save(&self.path) {
                Ok(()) => format!("Saved to {}", self.path.display()),
                Err(e) => format!("Could not save {}: {e}", self.path.display()),
            };
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }
}
