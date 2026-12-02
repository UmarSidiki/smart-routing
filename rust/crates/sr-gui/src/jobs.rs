//! One-shot background jobs (speed test, health check) the window can start and poll.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use eframe::egui;
use sr_diag::{Check, Facts};
use sr_dl::fetch::HttpFetcher;
use sr_dl::speedtest::{self, Report};
use sr_proxy::discover::{self, Found};

use crate::speed_view::Target;

/// How long the speed test reads on each connection.
pub const WINDOW: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, Default)]
pub enum Job<T> {
    #[default]
    Idle,
    Running(String),
    Done(T),
    Failed(String),
}

pub type Shared<T> = Arc<Mutex<Job<T>>>;

/// The speed test's live samples in Mbit/s, one list per phase (each link, then all together).
pub type Live = Arc<Mutex<Vec<Vec<f32>>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn get<T: Clone>(j: &Shared<T>) -> Job<T> {
    lock(j).clone()
}

/// Forget a finished job, so the next look starts afresh.
pub fn reset<T>(j: &Shared<T>) {
    let mut job = lock(j);
    if !matches!(*job, Job::Running(_)) {
        *job = Job::Idle;
    }
}

pub fn is_running<T>(j: &Shared<T>) -> bool {
    matches!(*lock(j), Job::Running(_))
}

/// Measure every target alone, then all together, on a background thread. Setting `stop` ends
/// the test early.
pub fn start_speedtest(
    ctx: egui::Context,
    job: &Shared<Report>,
    live: &Live,
    stop: &Arc<AtomicBool>,
    targets: Vec<Target>,
) {
    if is_running(job) {
        return;
    }
    if targets.is_empty() {
        *lock(job) = Job::Failed(
            "No connection is online. Connect Wi-Fi, Ethernet, a USB tether or a phone proxy, then try again."
                .into(),
        );
        return;
    }
    stop.store(false, Ordering::Relaxed);
    *lock(job) = Job::Running("starting".into());
    *lock(live) = vec![Vec::new(); targets.len() + 1];
    let (job, live, stop) = (Arc::clone(job), Arc::clone(live), Arc::clone(stop));
    thread::spawn(move || {
        let names: Vec<String> = targets.iter().map(|t| t.name.clone()).collect();
        let routes: Vec<_> = targets.into_iter().map(|t| t.route).collect();
        let result = HttpFetcher::with_routes(&routes)
            .map_err(|e| e.to_string())
            .map(|fetcher| {
                let phase = |label: &str| {
                    *lock(&job) = Job::Running(label.to_owned());
                    ctx.request_repaint();
                };
                speedtest::run(
                    &fetcher,
                    &names,
                    &speedtest::URLS,
                    WINDOW,
                    &stop,
                    &phase,
                    &|phase, mbit| {
                        if let Some(list) = lock(&live).get_mut(phase) {
                            list.push(mbit);
                        }
                        ctx.request_repaint();
                    },
                )
            });
        *lock(&job) = match result {
            Ok(r) => Job::Done(r),
            Err(e) => Job::Failed(e),
        };
        ctx.request_repaint();
    });
}

#[derive(Clone, Debug)]
pub struct Health {
    pub facts: Facts,
    pub checks: Vec<Check>,
    pub log: String,
}

pub fn start_health(ctx: egui::Context, job: &Shared<Health>) {
    if is_running(job) {
        return;
    }
    *lock(job) = Job::Running("checking".into());
    let job = Arc::clone(job);
    thread::spawn(move || {
        let facts = sr_diag::collect::facts(
            sr_platform::host().interfaces().unwrap_or_default(),
            sr_platform::is_root(),
        );
        let checks = sr_diag::run_checks(&facts);
        let log = sr_diag::collect::log_tail(80);
        *lock(&job) = Job::Done(Health { facts, checks, log });
        ctx.request_repaint();
    });
}

/// Apply fixes one after another, then check health again. The result is a one-line summary.
pub fn start_fixes(
    ctx: egui::Context,
    fixes: Vec<sr_diag::Fix>,
    result: &Shared<String>,
    health: &Shared<Health>,
) {
    if is_running(result) || fixes.is_empty() {
        return;
    }
    *lock(result) = Job::Running("fixing".into());
    let (result, health) = (Arc::clone(result), Arc::clone(health));
    thread::spawn(move || {
        let mut notes = Vec::new();
        let mut failed = false;
        for fix in fixes {
            match sr_diag::fix::apply(fix) {
                Ok(t) => notes.push(t),
                Err(e) => {
                    failed = true;
                    notes.push(format!("{}: {e}", fix.label()));
                    break;
                }
            }
        }
        let summary = notes.join(" ");
        *lock(&result) = if failed {
            Job::Failed(summary)
        } else {
            Job::Done(summary)
        };
        // Give the service a moment to come up before measuring again.
        thread::sleep(Duration::from_secs(2));
        *lock(&health) = Job::Idle;
        start_health(ctx, &health);
    });
}

/// Look for a phone proxy on every connected link.
pub fn start_scan(ctx: egui::Context, job: &Shared<Vec<Found>>) {
    if is_running(job) {
        return;
    }
    *lock(job) = Job::Running("scanning".into());
    let job = Arc::clone(job);
    thread::spawn(move || {
        let pinned = sr_platform::Pinned::new(sr_platform::host());
        let links = pinned.platform().interfaces().unwrap_or_default();
        let dial = |link: &str, addr, t| pinned.dial(link, addr, t);
        *lock(&job) = Job::Done(discover::scan(&links, &dial));
        ctx.request_repaint();
    });
}
