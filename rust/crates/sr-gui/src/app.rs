use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use eframe::egui;
use sr_core::clock::SystemClock;
use sr_core::scheduler::SlotStats;
use sr_daemon::engine::Engine;
use sr_daemon::service;
use sr_linux::model::RoutePlan;

use crate::settings::Settings;
use crate::view;

struct Snapshot {
    stats: Vec<SlotStats>,
    plan: RoutePlan,
}

/// Probing blocks for seconds, so the engine runs on its own thread and the UI only reads results.
fn spawn_worker(ctx: egui::Context) -> Receiver<Snapshot> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut engine = Engine::new(Arc::new(SystemClock::new()), 1);
        loop {
            if let Ok(round) = service::run_once(&mut engine, false) {
                let snap = Snapshot {
                    stats: engine
                        .scheduler
                        .lock()
                        .map(|s| s.snapshot())
                        .unwrap_or_default(),
                    plan: round.plan,
                };
                if tx.send(snap).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            thread::sleep(Duration::from_secs(2));
            engine.tick(2.0);
        }
    });
    rx
}

pub struct App {
    rx: Option<Receiver<Snapshot>>,
    latest: Option<Snapshot>,
    settings: Settings,
}

impl App {
    pub fn new() -> Self {
        Self {
            rx: None,
            latest: None,
            settings: Settings::load(),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let rx = self
            .rx
            .get_or_insert_with(|| spawn_worker(ui.ctx().clone()));
        while let Ok(s) = rx.try_recv() {
            self.latest = Some(s);
        }
        ui.heading("Smart Routing");
        let Some(snap) = &self.latest else {
            ui.label("Looking at your connections…");
            return;
        };
        egui::Grid::new("links")
            .striped(true)
            .num_columns(5)
            .show(ui, |ui| {
                for h in [
                    "Connection",
                    "Status",
                    "Share",
                    "Speed (Mbit/s)",
                    "Total (MB)",
                ] {
                    ui.strong(h);
                }
                ui.end_row();
                for r in view::rows(&snap.stats, &snap.plan) {
                    ui.label(if r.phone {
                        format!("{} (phone)", r.name)
                    } else {
                        r.name.clone()
                    });
                    ui.label(r.status);
                    ui.label(r.share.to_string());
                    ui.label(format!("{:.1}", r.speed_mbit));
                    ui.label(format!("{:.1}", r.total_mb));
                    ui.end_row();
                }
            });
        for w in &snap.plan.warnings {
            ui.colored_label(egui::Color32::YELLOW, w);
        }
        let names: Vec<String> = snap
            .stats
            .iter()
            .filter(|s| s.present)
            .map(|s| s.name.clone())
            .collect();
        egui::CollapsingHeader::new("Settings").show(ui, |ui| self.settings.show(ui, &names));
    }
}
