//! Speed test: each connection alone, then all of them together, drawn live as it runs.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Color32, RichText, Ui};
use sr_dl::speedtest::{suggest_shares, Report, SAMPLE_EVERY, STREAMS};

use super::{home, title};
use crate::icons;
use crate::jobs::{self, Job, WINDOW};
use crate::model::Model;
use crate::theme;
use crate::widgets::{
    card, chart_slots, danger_button, grid, muted, primary_button, secondary_button, section, Line,
};

/// Where one phase of the test is.
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Waiting,
    Testing,
    Done,
}

/// One phase of the test as the page shows it.
struct Phase {
    name: String,
    color: Color32,
    samples: Vec<f32>,
    result: Option<Result<f64, String>>,
    stage: Stage,
}

impl Phase {
    /// The number to show: the result once there is one, else the latest live reading.
    fn speed(&self) -> Option<f64> {
        match &self.result {
            Some(Ok(v)) => Some(*v),
            Some(Err(_)) => None,
            None => self.samples.last().map(|v| f64::from(*v)),
        }
    }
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
    let running = matches!(job, Job::Running(_));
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
    // While running, the phase being tested is the last one with samples (or the first).
    let current = samples.iter().rposition(|s| !s.is_empty()).unwrap_or(0);
    let stage = |i: usize, done: bool| match (running, done) {
        (_, true) => Stage::Done,
        (true, _) if i < current => Stage::Done,
        (true, _) if i == current => Stage::Testing,
        _ => Stage::Waiting,
    };
    let mut out: Vec<Phase> = links
        .into_iter()
        .zip(samples.iter())
        .enumerate()
        .map(|(i, ((link, result), samples))| {
            let (name, color) = look(m, &link);
            let done = result.is_some();
            Phase {
                name,
                color,
                samples: samples.clone(),
                result,
                stage: stage(i, done),
            }
        })
        .collect();
    let last = out.len();
    let done = combined.is_some();
    out.push(Phase {
        name: "All together".into(),
        color: theme::accent(),
        samples: samples.last().cloned().unwrap_or_default(),
        result: combined,
        stage: stage(last, done),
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
    let (targets, skipped) = m.speed_targets();
    let chosen: Vec<_> = targets
        .iter()
        .filter(|t| !m.speed_left_out.contains(&t.name))
        .cloned()
        .collect();
    // A running test keeps the list it started with, whatever is ticked meanwhile.
    let names: Vec<String> = if running {
        m.speed_names.clone()
    } else {
        chosen.iter().map(|t| t.name.clone()).collect()
    };
    let phases = phases(m, &job, &names);
    let started = running || matches!(job, Job::Done(_));
    card(ui, |ui| {
        ui.horizontal(|ui| {
            headline(ui, &job, &phases);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if running {
                    let stopping = m.speed_stop.load(Ordering::Relaxed);
                    if ui
                        .add_enabled(!stopping, danger_button(&format!("{}  Stop", icons::STOP)))
                        .clicked()
                    {
                        m.speed_stop.store(true, Ordering::Relaxed);
                    }
                } else {
                    let label = if matches!(job, Job::Done(_)) {
                        format!("{}  Run again", icons::ARROW_CLOCKWISE)
                    } else {
                        format!("{}  Start", icons::PLAY)
                    };
                    let button = if matches!(job, Job::Done(_)) {
                        secondary_button(&label)
                    } else {
                        primary_button(&label)
                    };
                    // Demo mode never touches the network.
                    let demo = m.is_demo();
                    let none = chosen.is_empty() && !targets.is_empty();
                    let r = ui.add_enabled(!demo && !none, button);
                    if demo {
                        r.on_disabled_hover_text("Not in demo mode: it would use your network.");
                    } else if none {
                        r.on_disabled_hover_text("Tick at least one connection below.");
                    } else if r.clicked() {
                        m.speed_names = chosen.iter().map(|t| t.name.clone()).collect();
                        jobs::start_speedtest(
                            m.ctx.clone(),
                            &m.speed,
                            &m.speed_live,
                            &m.speed_stop,
                            chosen.clone(),
                        );
                    }
                }
            });
        });
        if running {
            ui.add_space(6.0);
            progress(ui, &phases);
        } else if !targets.is_empty() {
            ui.add_space(6.0);
            chooser(ui, m, &targets);
        }
        if let Job::Failed(e) = &job {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("{}  {e}", icons::X_CIRCLE)).color(theme::bad()));
        }
    });
    ui.add_space(8.0);
    if started || !phases.is_empty() {
        tiles(ui, &phases);
    }
    if started {
        ui.add_space(8.0);
        card(ui, |ui| graph(ui, &phases));
    }
    ui.add_space(6.0);
    muted(
        ui,
        format!(
            "Downloads from Cloudflare (OVH as a backup), {STREAMS} at a time, for {} seconds per connection: about {} seconds in all. On a phone this uses mobile data.",
            WINDOW.as_secs(),
            WINDOW.as_secs() as usize * (names.len() + 1),
        ),
    );
    for note in &skipped {
        ui.label(RichText::new(format!("{}  {note}", icons::INFO)).color(theme::muted()));
    }
    if let Job::Done(report) = &job {
        ui.add_space(8.0);
        use_results(ui, m, report);
    }
}

/// A tick box per connection, to leave some out of the next test (a phone on a small data plan,
/// say). Every connection is ticked until the person unticks it.
fn chooser(ui: &mut Ui, m: &mut Model, targets: &[crate::speed_view::Target]) {
    ui.horizontal_wrapped(|ui| {
        muted(ui, "Test:");
        for t in targets {
            let (label, _) = look(m, &t.name);
            let label = if t.route.proxy.is_some() && !label.to_lowercase().contains("proxy") {
                format!("{label} (proxy)")
            } else {
                label
            };
            let mut on = !m.speed_left_out.contains(&t.name);
            if ui.checkbox(&mut on, label).changed() {
                if on {
                    m.speed_left_out.remove(&t.name);
                } else {
                    m.speed_left_out.insert(t.name.clone());
                }
            }
        }
    });
}

/// The big number: the live speed while testing, the combined result when done.
fn headline(ui: &mut Ui, job: &Job<Report>, phases: &[Phase]) {
    let (value, what, color) = match job {
        Job::Running(step) => match phases.iter().find(|p| p.stage == Stage::Testing) {
            Some(p) if !p.samples.is_empty() && step != "all together" => (
                format!("{:.1}", p.samples.last().copied().unwrap_or(0.0)),
                format!("Testing {}", p.name),
                p.color,
            ),
            Some(p) if !p.samples.is_empty() => (
                format!("{:.1}", p.samples.last().copied().unwrap_or(0.0)),
                "All connections at once".into(),
                p.color,
            ),
            _ => (
                "…".into(),
                "Connecting to the test server".into(),
                theme::muted(),
            ),
        },
        Job::Done(r) => match &r.combined {
            Ok(v) => (
                format!("{v:.1}"),
                "All connections together".into(),
                theme::accent(),
            ),
            Err(e) if e == "stopped" => ("—".into(), "Stopped".into(), theme::muted()),
            Err(_) => ("—".into(), "No result together".into(), theme::muted()),
        },
        _ => (
            "—".into(),
            "Press Start to measure your connections".into(),
            theme::muted(),
        ),
    };
    ui.label(
        RichText::new(value)
            .font(egui::FontId::new(44.0, theme::semibold()))
            .color(color),
    );
    ui.vertical(|ui| {
        ui.add_space(10.0);
        ui.label(RichText::new("Mbit/s").color(theme::muted()));
        ui.label(RichText::new(what).strong());
    });
}

/// "Step 2 of 4" and a bar for the whole run, from the samples so far.
fn progress(ui: &mut Ui, phases: &[Phase]) {
    let per_phase = (WINDOW.as_secs_f32() / SAMPLE_EVERY.as_secs_f32()).max(1.0);
    let current = phases
        .iter()
        .position(|p| p.stage == Stage::Testing)
        .unwrap_or(0);
    let within = (phases.get(current).map_or(0, |p| p.samples.len()) as f32 / per_phase).min(1.0);
    let fraction = (current as f32 + within) / phases.len().max(1) as f32;
    let name = phases.get(current).map_or("", |p| p.name.as_str());
    muted(
        ui,
        format!("Step {} of {} · {name}", current + 1, phases.len()),
    );
    ui.add(
        egui::ProgressBar::new(fraction)
            .desired_height(6.0)
            .fill(theme::accent()),
    );
}

/// One tile per phase: colour, name, speed and where it is, with an icon so state never rests
/// on colour alone.
fn tiles(ui: &mut Ui, phases: &[Phase]) {
    let refs: Vec<&Phase> = phases.iter().collect();
    // Bars compare finished results on one scale, the fastest filling its tile.
    let top = phases
        .iter()
        .filter_map(|p| p.result.as_ref()?.as_ref().ok().copied())
        .fold(1.0, f64::max);
    grid(ui, &refs, 190.0, 4, |ui, p| {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 5.0, p.color);
                ui.add(egui::Label::new(RichText::new(&p.name).strong()).truncate());
            });
            match (p.stage, &p.result, p.speed()) {
                (_, Some(Err(e)), _) => {
                    let stopped = e == "stopped";
                    ui.label(
                        RichText::new(if stopped { "—" } else { "Failed" })
                            .font(egui::FontId::new(22.0, theme::semibold()))
                            .color(if stopped {
                                theme::muted()
                            } else {
                                theme::bad()
                            }),
                    );
                    let (icon, color) = if stopped {
                        (icons::STOP, theme::muted())
                    } else {
                        (icons::X_CIRCLE, theme::bad())
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{icon}  {e}")).small().color(color),
                        )
                        .wrap(),
                    );
                }
                (Stage::Waiting, _, _) => {
                    ui.label(
                        RichText::new("—")
                            .font(egui::FontId::new(22.0, theme::semibold()))
                            .color(theme::muted()),
                    );
                    muted(ui, "Waiting");
                }
                (stage, _, speed) => {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(speed.map_or("…".into(), |v| format!("{v:.1}")))
                                .font(egui::FontId::new(22.0, theme::semibold()))
                                .color(p.color),
                        );
                        ui.label(RichText::new("Mbit/s").small().color(theme::muted()));
                    });
                    if stage == Stage::Testing {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            muted(ui, "Testing…");
                        });
                    } else {
                        let share = speed.map_or(0.0, |v| (v / top) as f32);
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 6.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(rect, 3, theme::bg());
                        let fill = egui::Rect::from_min_size(
                            rect.min,
                            egui::vec2((rect.width() * share).max(4.0), rect.height()),
                        );
                        ui.painter().rect_filled(fill, 3, p.color);
                        ui.label(
                            RichText::new(format!("{}  Done", icons::CHECK))
                                .small()
                                .color(theme::good()),
                        );
                    }
                }
            }
        });
    });
}

/// Speed over time for every phase on one scale, so the combined line shows what sharing adds.
fn graph(ui: &mut Ui, phases: &[Phase]) {
    let slots = (WINDOW.as_secs_f32() / SAMPLE_EVERY.as_secs_f32()).round() as usize;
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
    ui.label(RichText::new("Live speed").strong());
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

fn use_results(ui: &mut Ui, m: &mut Model, report: &Report) {
    let speeds: Vec<Option<f64>> = report
        .per_link
        .iter()
        .map(|(_, r)| r.as_ref().ok().copied())
        .collect();
    if speeds.iter().flatten().count() < 2 {
        // Shares only matter between two or more measured connections.
        return;
    }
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
