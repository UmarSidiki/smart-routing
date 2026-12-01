//! Everything the window talks to: the engine thread, the local proxy and downloads.
//! The UI never blocks on any of it; it reads snapshots and shared state.

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use sr_core::clock::SystemClock;
use sr_core::scheduler::{Scheduler, SlotStats};
use sr_daemon::engine::Engine;
use sr_daemon::service;
use sr_dl::fetch::HttpFetcher;
use sr_dl::run::{self, Options};
use sr_linux::model::{Interface, RoutePlan};
use sr_platform::Pinned;
use sr_proxy::dial::PlatformDialer;
use sr_proxy::server::Proxy;

const ROUND: Duration = Duration::from_secs(2);

pub struct Snapshot {
    pub stats: Vec<SlotStats>,
    pub plan: RoutePlan,
    pub interfaces: Vec<Interface>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub enum DownloadState {
    #[default]
    Idle,
    Running {
        done: u64,
        total: u64,
        started: Instant,
    },
    Done {
        dest: PathBuf,
        bytes: u64,
        secs: f64,
        per_link: Vec<(String, u64)>,
    },
    Failed(String),
}

struct ProxyRun {
    stop: Arc<AtomicBool>,
    listen: String,
}

pub struct Backend {
    rx: Receiver<Snapshot>,
    scheduler: Arc<Mutex<Scheduler>>,
    pinned: Arc<Pinned>,
    proxy: Option<ProxyRun>,
    download: Arc<Mutex<DownloadState>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Backend {
    pub fn start(ctx: egui::Context) -> Self {
        let mut engine = Engine::new(Arc::new(SystemClock::new()), 0x5eed);
        let scheduler = Arc::clone(&engine.scheduler);
        let pinned = Arc::clone(&engine.pinned);
        let (tx, rx) = mpsc::channel();
        let worker_pinned = Arc::clone(&pinned);
        let worker_sched = Arc::clone(&scheduler);
        // Probing blocks for seconds, so rounds run on their own thread.
        thread::spawn(move || loop {
            let (plan, error) = match service::run_once(&mut engine, false) {
                Ok(round) => (round.plan, None),
                Err(e) => (RoutePlan::default(), Some(e)),
            };
            let snap = Snapshot {
                stats: lock(&worker_sched).snapshot(),
                plan,
                interfaces: worker_pinned.platform().interfaces().unwrap_or_default(),
                error,
            };
            if tx.send(snap).is_err() {
                return;
            }
            ctx.request_repaint();
            thread::sleep(ROUND);
            engine.tick(ROUND.as_secs_f64());
        });
        Self {
            rx,
            scheduler,
            pinned,
            proxy: None,
            download: Arc::default(),
        }
    }

    pub fn poll(&self) -> Vec<Snapshot> {
        self.rx.try_iter().collect()
    }

    pub fn proxy_listen(&self) -> Option<&str> {
        self.proxy.as_ref().map(|p| p.listen.as_str())
    }

    pub fn start_proxy(&mut self, listen: &str) -> Result<(), String> {
        if self.proxy.is_some() {
            return Ok(());
        }
        let listener =
            TcpListener::bind(listen).map_err(|e| format!("cannot listen on {listen}: {e}"))?;
        let config = service::load_config(&|_| {});
        let proxy = Arc::new(Proxy::new(
            Arc::clone(&self.scheduler),
            Arc::new(PlatformDialer::new(
                Arc::clone(&self.pinned),
                service::upstreams(&config),
            )),
            Duration::from_secs(8),
        ));
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        thread::spawn(move || proxy.serve_until(listener, &flag));
        self.proxy = Some(ProxyRun {
            stop,
            listen: listen.to_owned(),
        });
        Ok(())
    }

    pub fn stop_proxy(&mut self) {
        if let Some(p) = self.proxy.take() {
            p.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn download_state(&self) -> DownloadState {
        lock(&self.download).clone()
    }

    pub fn start_download(
        &self,
        ctx: egui::Context,
        url: String,
        dest: PathBuf,
        links: Vec<String>,
    ) {
        let state = Arc::clone(&self.download);
        *lock(&state) = DownloadState::Running {
            done: 0,
            total: 0,
            started: Instant::now(),
        };
        thread::spawn(move || {
            let result = HttpFetcher::new(&links.iter().cloned().map(Some).collect::<Vec<_>>())
                .map_err(|e| e.to_string())
                .and_then(|fetcher| {
                    let progress = |done: u64, total: u64| {
                        let mut s = lock(&state);
                        if let DownloadState::Running { started, .. } = *s {
                            *s = DownloadState::Running {
                                done,
                                total,
                                started,
                            };
                        }
                        ctx.request_repaint();
                    };
                    run::download(
                        &fetcher,
                        &url,
                        &dest,
                        &links,
                        None,
                        &Options::default(),
                        &progress,
                    )
                });
            *lock(&state) = match result {
                Ok(s) => DownloadState::Done {
                    dest,
                    bytes: s.bytes,
                    secs: s.secs,
                    per_link: links.into_iter().zip(s.per_link).collect(),
                },
                Err(e) => DownloadState::Failed(e),
            };
            ctx.request_repaint();
        });
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.stop_proxy();
    }
}
