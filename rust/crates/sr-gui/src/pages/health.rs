use eframe::egui::{self, RichText, Ui};
use sr_diag::Level;

use super::title;
use crate::icons;
use crate::jobs::{self, Job};
use crate::model::Model;
use crate::theme;
use crate::widgets::{card, muted, primary_button};

#[derive(Default)]
pub struct State {
    started: bool,
    saved: Option<Result<String, String>>,
}

pub fn show(ui: &mut Ui, m: &mut Model, st: &mut State) {
    title(
        ui,
        "Health",
        "Checks that everything is set up, with a fix for anything that is not.",
    );
    if !st.started {
        st.started = true;
        jobs::start_health(m.ctx.clone(), &m.health);
    }
    let job = jobs::get(&m.health);
    ui.horizontal(|ui| {
        let busy = matches!(job, Job::Running(_));
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(format!("{}  Check again", icons::ARROW_CLOCKWISE)),
            )
            .clicked()
        {
            jobs::start_health(m.ctx.clone(), &m.health);
        }
        if busy {
            ui.spinner();
        }
    });
    let Job::Done(health) = job else {
        return;
    };
    let fixes: Vec<sr_diag::Fix> = health.checks.iter().filter_map(|c| c.action).collect();
    fix_bar(ui, m, &fixes);
    card(ui, |ui| {
        for c in &health.checks {
            let (icon, color) = match c.level {
                Level::Ok => (icons::CHECK_CIRCLE, theme::good()),
                Level::Warn => (icons::WARNING, theme::warn()),
                Level::Fail => (icons::X_CIRCLE, theme::bad()),
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).size(15.0).color(color));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(c.name).font(egui::FontId::new(13.5, theme::semibold())),
                    );
                    ui.label(RichText::new(&c.detail).color(theme::muted()));
                    if !c.fix.is_empty() {
                        ui.label(RichText::new(format!("Fix: {}", c.fix)).color(color));
                    }
                });
                if let Some(action) = c.action {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(primary_button(action.label())).clicked() {
                            jobs::start_fixes(m.ctx.clone(), vec![action], &m.fix, &m.health);
                        }
                    });
                }
            });
            ui.add_space(4.0);
        }
    });
    let report = sr_diag::report(&health.facts, &health.checks, &health.log);
    card(ui, |ui| {
        ui.label(RichText::new("Support report").font(egui::FontId::new(14.5, theme::semibold())));
        muted(
            ui,
            "Checks, connections and the recent log. Addresses are masked, so it is safe to share.",
        );
        ui.horizontal(|ui| {
            if ui
                .add(primary_button(&format!("{}  Copy", icons::COPY)))
                .clicked()
            {
                ui.ctx().copy_text(report.clone());
                st.saved = Some(Ok("Copied to the clipboard.".into()));
            }
            if ui
                .button(format!("{}  Save to a file", icons::FLOPPY_DISK))
                .clicked()
            {
                st.saved = Some(save(&report));
            }
        });
        match &st.saved {
            Some(Ok(t)) => ui.colored_label(theme::good(), t),
            Some(Err(t)) => ui.colored_label(theme::bad(), t),
            None => ui.label(""),
        };
    });
}

fn fix_bar(ui: &mut Ui, m: &Model, fixes: &[sr_diag::Fix]) {
    match jobs::get(&m.fix) {
        Job::Running(_) => {
            ui.horizontal(|ui| {
                ui.spinner();
                muted(ui, "Fixing. Approve the password prompt if one appears.");
            });
        }
        Job::Done(t) => {
            ui.colored_label(theme::good(), t);
        }
        Job::Failed(t) => {
            ui.colored_label(theme::bad(), t);
        }
        Job::Idle => {}
    }
    if fixes.len() > 1
        && !jobs::is_running(&m.fix)
        && ui.add(primary_button("Fix everything")).clicked()
    {
        jobs::start_fixes(m.ctx.clone(), fixes.to_vec(), &m.fix, &m.health);
    }
}

fn save(report: &str) -> Result<String, String> {
    let dir = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let path = dir.join("smart-routing-report.txt");
    std::fs::write(&path, report)
        .map(|()| format!("Saved to {}", path.display()))
        .map_err(|e| format!("Could not save: {e}"))
}
