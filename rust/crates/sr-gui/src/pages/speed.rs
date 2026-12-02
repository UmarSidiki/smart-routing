//! Speed test: each connection alone, then all together, drawn live as it runs.

use eframe::egui::{self, Color32, RichText, Ui};
use sr_dl::speedtest::{suggest_shares, Report, SAMPLE_EVERY};

use super::{home, title};
use crate::icons;
use crate::jobs::{self, Job};
use crate::model::Model;
use crate::theme;
use crate::widgets::{chart_slots, muted, primary_button, secondary_button, section, Line};

/// Seconds each phase reads, as the job runs it.
const WINDOW_SECS: f32 = 6.0;

/// One phase of the test as the page shows it.
struct Phase {
    name: String,
    color: Color32,
    samples: Vec<f32>,
    result: Option<Result<f64, String>>,
}

/// Name and colour of a link, as Home shows it.
fn look(m: &Model, link: &str) -> (String, Color32) {
    m.snapshot
        .as_ref()
        .and_then(|s| s.stats.iter().find(|l| l.name == link))
        .map_or_else(
            || (link.to_owned(), theme::swatch("slate")),
            |l| home::name_and_color(m, l),
        )
}

/// Every phase, from the finished report or from the live samples of a running test.
fn phases(m: &Model, job: &Job<Report>, names: &[String]) -> Vec<Phase> {
    let live = m
        .speed_live
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let (links, mut samples, combined): (Vec<_>, Vec<Vec<f32>>, _) = match job {
        Job::Done(r) => (
            r.per_link
                .iter()
                .map(|(n, r)| (n.clone(), Some(r.clone())))
                .collect(),
            r.samples.clone(),
            Some(r.combined.clone()),
        ),
        _ => (
            names.iter().map(|n| (n.clone(), None)).collect(),
            live,
            None,
        ),
    };
    samples.resize(links.len() + 1, Vec::new());
    let mut out: Vec<Phase> = links
        .into_iter()
        .zip(samples.iter())
        .map(|((link, result), samples)| {
            let (name, color) = look(m, &link);
            Phase {
                name,
                color,
                samples: samples.clone(),
                result,
            }
        })
        .collect();
    out.push(Phase {
        name: "All together".into(),
        color: theme::accent(),
        samples: samples.last().cloned().unwrap_or_default(),
        result: combined,
    });
    out
}

pub fn show(ui: &mut Ui, m: &mut Model) {
    title(
        ui,
        "Speed test",
        "Measures every connection alone, then all of them together.",
    );
    let job = jobs::get(&m.speed);
    let running = matches!(job, Job::Running(_));
    let names = m.link_names();
    let phases = phases(m, &job, &names);
    let started = running || matches!(job, Job::Done(_));
    section(ui, "Download speed", None, |ui| {
        headline(ui, &job, &phases);
        ui.add_space(4.0);
        if started {
            graph(ui, &phases);
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let (label, button) = if matches!(job, Job::Done(_)) {
                (
                    format!("{}  Run again", icons::ARROW_CLOCKWISE),
                    secondary_button as fn(&str) -> egui::Button<'static>,
                )
            } else {
                (format!("{}  Run speed test", icons::GAUGE), primary_button as _)
            };
            if ui.add_enabled(!running, button(&label)).clicked() {
                jobs::start_speedtest(m.ctx.clone(), &m.speed, &m.speed_live, names.clone());
            }
            if let Job::Failed(e) = &job {
                ui.label(RichText::new(format!("{}  {e}", icons::X_CIRCLE)).color(theme::bad()));
            } else {
                muted(
                    ui,
                    format!(
                        "Reads a test file for {WINDOW_SECS:.0} seconds per connection, about {} seconds in all.",
                        (WINDOW_SECS as usize) * (names.len() + 1)
                    ),
                );
            }
        });
    });
    if let Job::Done(report) = &job {
        results(ui, &phases);
        use_results(ui, m, report);
    }
}

/// The big number: the live speed while testing, the combined result when done.
fn headline(ui: &mut Ui, job: &Job<Report>, phases: &[Phase]) {
    let (value, what, color) = match job {
        Job::Running(step) => {
            let current = phases
                .iter()
                .enumerate()
                .rev()
                .find(|(_, p)| !p.samples.is_empty());
            match current {
                Some((i, p)) => (
                    format!("{:.1}", p.samples.last().copied().unwrap_or(0.0)),
                    format!("Testing {} · {} of {}", p.name, i + 1, phases.len()),
                    p.color,
                ),
                None => (
                    "…".into(),
                    format!("Connecting to the test server ({step})"),
                    theme::muted(),
                ),
            }
        }
        Job::Done(r) => match &r.combined {
            Ok(v) => (
                format!("{v:.1}"),
                "All connections together".into(),
                theme::accent(),
            ),
            Err(_) => ("—".into(), "No result together".into(), theme::muted()),
        },
        _ => ("—".into(), "Not tested yet".into(), theme::muted()),
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(value)
                .font(egui::FontId::new(40.0, theme::semibold()))
                .color(color),
        );
        ui.vertical(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Mbit/s").color(theme::muted()));
            ui.label(RichText::new(what).strong());
        });
        if matches!(job, Job::Running(_)) {
            ui.spinner();
        }
    });
}

/// Speed over time for every phase on one scale, so the combined line shows what sharing adds.
fn graph(ui: &mut Ui, phases: &[Phase]) {
    let slots = (WINDOW_SECS / SAMPLE_EVERY.as_secs_f32()).round() as usize;
    // The combined line first: the chart fills under its first line.
    let lines: Vec<Line<'_>> = phases
        .iter()
        .rev()
        .filter(|p| !p.samples.is_empty())
        .map(|p| Line {
            label: &p.name,
            values: &p.samples,
            color: p.color,
        })
        .collect();
    if lines.is_empty() {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 180.0),
            egui::Sense::hover(),
        );
        ui.painter().rect_filled(rect, 8, theme::bg());
        return;
    }
    chart_slots(ui, 180.0, &lines, slots);
}

fn results(ui: &mut Ui, phases: &[Phase]) {
    let top = phases
        .iter()
        .filter_map(|p| p.result.as_ref()?.as_ref().ok().copied())
        .fold(1.0, f64::max);
    section(ui, "Results", None, |ui| {
        for (i, p) in phases.iter().enumerate() {
            if i + 1 == phases.len() {
                ui.separator();
            }
            if let Some(r) = &p.result {
                bar(
                    ui,
                    &p.name,
                    r.as_ref().map_err(String::as_str),
                    top,
                    p.color,
                );
            }
        }
    });
}

fn use_results(ui: &mut Ui, m: &mut Model, report: &Report) {
    let speeds: Vec<Option<f64>> = report
        .per_link
        .iter()
        .map(|(_, r)| r.as_ref().ok().copied())
        .collect();
    let shares = suggest_shares(&speeds);
    section(ui, "Use these results", None, |ui| {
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
                ui.label(RichText::new(format!("{}  {t}", icons::CHECK)).color(theme::good()));
            }
            Some(Err(t)) => {
                ui.label(RichText::new(format!("{}  {t}", icons::X_CIRCLE)).color(theme::bad()));
            }
            _ => {}
        }
    });
}

fn bar(ui: &mut Ui, name: &str, speed: Result<&f64, &str>, top: f64, color: Color32) {
    const LABEL: f32 = 140.0;
    const VALUE: f32 = 100.0;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LABEL, 22.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(LABEL);
                ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
            },
        );
        match speed {
            Ok(mbit) => {
                let width = (ui.available_width() - VALUE).max(40.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width, 12.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 6, theme::bg());
                let fill = egui::Rect::from_min_size(
                    rect.min,
                    egui::vec2(
                        (rect.width() * (*mbit / top) as f32).max(6.0),
                        rect.height(),
                    ),
                );
                ui.painter().rect_filled(fill, 6, color);
                ui.label(RichText::new(format!("{mbit:.1} Mbit/s")).strong());
            }
            Err(e) => {
                ui.label(RichText::new(format!("{}  {e}", icons::X_CIRCLE)).color(theme::bad()));
            }
        }
    });
}
