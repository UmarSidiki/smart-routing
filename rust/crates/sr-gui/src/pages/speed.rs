use eframe::egui::{self, RichText, Ui};
use sr_dl::speedtest::{suggest_shares, Report};

use super::title;
use crate::icons;
use crate::jobs::{self, Job};
use crate::model::Model;
use crate::theme;
use crate::widgets::{card, muted, primary_button};

pub fn show(ui: &mut Ui, m: &mut Model) {
    title(
        ui,
        "Speed test",
        "Measure every connection alone, then all together.",
    );
    let job = jobs::get(&m.speed);
    card(ui, |ui| {
        let running = matches!(job, Job::Running(_));
        ui.horizontal(|ui| {
            let label = format!("{}  Run speed test", icons::GAUGE);
            if ui.add_enabled(!running, primary_button(&label)).clicked() {
                jobs::start_speedtest(m.ctx.clone(), &m.speed, m.link_names());
            }
            match &job {
                Job::Running(what) => {
                    ui.spinner();
                    muted(ui, format!("Testing {what}… about 6 seconds each"));
                }
                Job::Failed(e) => {
                    ui.colored_label(theme::bad(), e);
                }
                _ => {
                    muted(
                        ui,
                        "Reads a few seconds of a 100 MB test file per connection.",
                    );
                }
            }
        });
    });
    if let Job::Done(report) = job {
        results(ui, m, &report);
    }
}

fn results(ui: &mut Ui, m: &mut Model, report: &Report) {
    let top = report
        .per_link
        .iter()
        .filter_map(|(_, r)| r.as_ref().ok().copied())
        .fold(report.combined.as_ref().copied().unwrap_or(0.0), f64::max)
        .max(1.0);
    card(ui, |ui| {
        for (name, r) in &report.per_link {
            bar(
                ui,
                name,
                r.as_ref().map_err(String::as_str),
                top,
                theme::accent(),
            );
        }
        ui.separator();
        bar(
            ui,
            "All together",
            report.combined.as_ref().map_err(String::as_str),
            top,
            theme::good(),
        );
    });
    let speeds: Vec<Option<f64>> = report
        .per_link
        .iter()
        .map(|(_, r)| r.as_ref().ok().copied())
        .collect();
    let shares = suggest_shares(&speeds);
    card(ui, |ui| {
        ui.label(
            RichText::new("Use these results").font(egui::FontId::new(14.5, theme::semibold())),
        );
        muted(
            ui,
            "Gives faster connections a bigger share (1× to 5×) and switches balancing from measured speed to these shares. Connections that failed stay as they are.",
        );
        let label = format!("{}  Set shares from this test", icons::CHECK_CIRCLE);
        if ui.add(primary_button(&label)).clicked() {
            for ((name, _), share) in report.per_link.iter().zip(shares) {
                if let Some(share) = share {
                    m.store.config.set_share(name, share);
                }
            }
            m.store.config.auto_weights = false;
            m.store.save();
            m.store.message = Some(Ok("Shares set; balancing now follows your shares.".into()));
        }
        match &m.store.message {
            Some(Ok(t)) if t.starts_with("Shares set") => {
                ui.colored_label(theme::good(), t);
            }
            Some(Err(t)) => {
                ui.colored_label(theme::bad(), t);
            }
            _ => {}
        }
    });
}

fn bar(ui: &mut Ui, name: &str, speed: Result<&f64, &str>, top: f64, color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [110.0, 20.0],
            egui::Label::new(RichText::new(name).strong()),
        );
        match speed {
            Ok(mbit) => {
                let width = (ui.available_width() - 110.0).max(40.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width, 14.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 7, theme::bg());
                let fill = egui::Rect::from_min_size(
                    rect.min,
                    egui::vec2(
                        (rect.width() * (*mbit / top) as f32).max(6.0),
                        rect.height(),
                    ),
                );
                ui.painter().rect_filled(fill, 7, color);
                ui.label(format!("{mbit:.1} Mbit/s"));
            }
            Err(e) => {
                ui.colored_label(theme::bad(), format!("{}  {e}", icons::X_CIRCLE));
            }
        }
    });
}
