//! App rules: which connections one app may use, its backup and its cap.

use eframe::egui::{self, RichText, Ui};
use sr_config::AppRule;

use super::title;
use crate::model::Model;
use crate::theme;
use crate::widgets::{card, muted, primary_button};

#[derive(Default)]
pub struct State {
    id: String,
    connections: String,
    backup: String,
    limit: f64,
    error: Option<String>,
}

pub fn show(ui: &mut Ui, m: &mut Model, st: &mut State) {
    title(
        ui,
        "Apps",
        "Choose which connections an app may use. Apps without a rule use every connection.",
    );
    if m.store.config.mode != sr_config::SharingMode::Vpn {
        card(ui, |ui| {
            ui.colored_label(
                theme::warn(),
                format!("{}  App rules need VPN mode.", crate::icons::WARNING),
            );
            if ui.add(primary_button("Switch to VPN mode")).clicked() {
                m.store.config.mode = sr_config::SharingMode::Vpn;
                m.store.save();
            }
        });
    }
    card(ui, |ui| {
        ui.label(RichText::new("Rules").size(15.0).strong());
        if m.store.config.apps.is_empty() {
            muted(ui, "No rules yet.");
        }
        let mut remove = None;
        for (i, rule) in m.store.config.apps.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&rule.id).strong());
                muted(
                    ui,
                    if rule.connections.is_empty() {
                        "every connection".to_owned()
                    } else {
                        rule.connections.join(", ")
                    },
                );
                if let Some(backup) = &rule.backup {
                    muted(ui, format!("backup {backup}"));
                }
                if rule.limit_mbit > 0.0 {
                    muted(ui, format!("cap {:.0} Mbit/s", rule.limit_mbit));
                }
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            m.store.config.apps.remove(i);
            m.store.save();
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut st.id)
                    .hint_text("app id, e.g. org.mozilla.firefox")
                    .desired_width(220.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut st.connections)
                    .hint_text("connections, comma separated")
                    .desired_width(200.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut st.backup)
                    .hint_text("backup (optional)")
                    .desired_width(140.0),
            );
            ui.add(
                egui::DragValue::new(&mut st.limit)
                    .range(0.0..=10_000.0)
                    .suffix(" Mbit/s"),
            );
            if ui.add(primary_button("Add rule")).clicked() {
                st.error = add(m, st).err();
            }
        });
        if let Some(e) = &st.error {
            ui.colored_label(theme::bad(), e);
        }
        muted(
            ui,
            "The id is the app's systemd scope or its executable, as `sr apps` lists it. Query it while the app is running.",
        );
    });
}

fn add(m: &mut Model, st: &mut State) -> Result<(), String> {
    let id = st.id.trim();
    if id.is_empty() {
        return Err("Give the app an id.".into());
    }
    if m.store.config.apps.iter().any(|r| r.id == id) {
        return Err(format!("There is already a rule for {id}."));
    }
    let list = |text: &str| -> Vec<String> {
        text.split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let connections = list(&st.connections);
    let backup = {
        let value = st.backup.trim();
        (!value.is_empty()).then(|| value.to_owned())
    };
    m.store.config.apps.push(AppRule {
        id: id.to_owned(),
        connections,
        backup,
        limit_mbit: st.limit,
    });
    m.store.save();
    *st = State::default();
    Ok(())
}
