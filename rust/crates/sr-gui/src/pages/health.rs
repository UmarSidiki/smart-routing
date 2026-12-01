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

impl State {
    /// Demo mode already has a finished health report; do not probe the real system.
    pub fn demo() -> Self {
        Self {
            started: true,
            saved: None,
        }
    }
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
            muted(ui, "Checking connections, service and kernel settings…");
        }
    });
    let Job::Done(health) = job else {
        return;
    };
    let problems = health
        .checks
        .iter()
        .filter(|c| c.level != Level::Ok)
        .count();
    let fixes: Vec<sr_diag::Fix> = health.checks.iter().filter_map(|c| c.action).collect();
    fix_bar(ui, m, &fixes, problems);
    card(ui, |ui| {
        if problems == 0 {
            ui.colored_label(
                theme::good(),
                format!("{}  Everything checks out.", icons::CHECK_CIRCLE),
            );
        }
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
                    if c.level != Level::Ok {
                        let what = if c.fix.is_empty() {
                            "What to do: see the message above.".to_owned()
                        } else {
                            format!("What to do: {}", c.fix)
                        };
                        ui.add(
                            egui::Label::new(RichText::new(what).color(color))
                                .wrap()
                                .selectable(true),
                        );
                    }
                });
                if let Some(action) = c.action {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(primary_button("Fix automatically")).clicked() {
                            jobs::start_fixes(m.ctx.clone(), vec![action], &m.fix, &m.health);
                        }
                        muted(ui, action.label());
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
            "Checks, connections and the recent log. Addresses, network names, serials and your home path are masked, so it is safe to share.",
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

fn fix_bar(ui: &mut Ui, m: &Model, fixes: &[sr_diag::Fix], problems: usize) {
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
    if fixes.is_empty() {
        if problems > 0 {
            muted(
                ui,
                "No automatic fix for the remaining items. Follow “What to do” below.",
            );
        }
        return;
    }
    if !jobs::is_running(&m.fix) {
        ui.horizontal(|ui| {
            let label = if fixes.len() == 1 {
                "Fix automatically".to_owned()
            } else {
                format!("Fix all {} problems automatically", fixes.len())
            };
            if ui.add(primary_button(&label)).clicked() {
                jobs::start_fixes(m.ctx.clone(), fixes.to_vec(), &m.fix, &m.health);
            }
            muted(
                ui,
                "Asks for your password through the desktop's permission prompt.",
            );
        });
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
