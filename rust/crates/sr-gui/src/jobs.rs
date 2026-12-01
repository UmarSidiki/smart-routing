//! One-shot background jobs (speed test, health check) the window can start and poll.

use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use eframe::egui;
use sr_diag::{Check, Facts};
use sr_dl::fetch::HttpFetcher;
use sr_dl::speedtest::{self, Report};

#[derive(Clone, Debug, Default)]
pub enum Job<T> {
    #[default]
    Idle,
    Running(String),
    Done(T),
    Failed(String),
}

pub type Shared<T> = Arc<Mutex<Job<T>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn get<T: Clone>(j: &Shared<T>) -> Job<T> {
    lock(j).clone()
}

pub fn is_running<T>(j: &Shared<T>) -> bool {
    matches!(*lock(j), Job::Running(_))
}

pub fn start_speedtest(ctx: egui::Context, job: &Shared<Report>, names: Vec<String>) {
    if is_running(job) {
        return;
    }
    *lock(job) = Job::Running("starting".into());
    let job = Arc::clone(job);
    thread::spawn(move || {
        let result = HttpFetcher::new(&names.iter().cloned().map(Some).collect::<Vec<_>>())
            .map_err(|e| e.to_string())
            .map(|fetcher| {
                let phase = |label: &str| {
                    *lock(&job) = Job::Running(label.to_owned());
                    ctx.request_repaint();
                };
                speedtest::run(
                    &fetcher,
                    &names,
                    speedtest::DEFAULT_URL,
                    Duration::from_secs(6),
                    &phase,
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
