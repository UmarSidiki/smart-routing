//! The note at the top of every page while the background service is not answering.

use eframe::egui::{self, RichText, Ui};

use crate::icons;
use crate::jobs::{self, Job};
use crate::model::Model;
use crate::theme;
use crate::widgets::{muted, primary_button, tinted_card};

/// Says plainly what works without the service and offers the one fix that matters. Nothing is
/// shown while the window talks to the service, or in demo mode.
pub fn service(ui: &mut Ui, m: &mut Model) {
    if !m.without_service() {
        return;
    }
    let installed = sr_diag::collect::service_installed();
    let fix = jobs::get(&m.fix);
    tinted_card(ui, theme::warn(), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(icons::WARNING).size(20.0).color(theme::warn()));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new("The background service is not running")
                        .font(egui::FontId::new(15.0, theme::semibold())),
                );
                muted(
                    ui,
                    if installed {
                        "Connections are not shared, and settings here are only this window's. The window switches to the service by itself once it runs."
                    } else {
                        "It is not installed. Install it to share connections and use phone proxies; the window switches to it by itself."
                    },
                );
                match &fix {
                    Job::Failed(e) => {
                        ui.label(
                            RichText::new(format!("{}  {e}", icons::X_CIRCLE)).color(theme::bad()),
                        );
                    }
                    Job::Done(t) if !t.is_empty() => {
                        ui.label(RichText::new(t).color(theme::muted()));
                    }
                    _ => {}
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let action = if installed {
                    sr_diag::fix::Fix::StartService
                } else {
                    sr_diag::fix::Fix::InstallService
                };
                let busy = matches!(fix, Job::Running(_));
                if busy {
                    ui.spinner();
                }
                if ui
                    .add_enabled(!busy, primary_button(action.label()))
                    .on_hover_text("Asks for your password")
                    .clicked()
                {
                    jobs::start_fixes(m.ctx.clone(), vec![action], &m.fix, &m.health);
                }
            });
        });
    });
    ui.add_space(12.0);
}
