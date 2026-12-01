//! Everything the window talks to: the engine thread and the local proxy.
//! The UI never blocks on any of it; it reads snapshots and shared state.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use eframe::egui;
use sr_core::clock::SystemClock;
use sr_core::scheduler::{Scheduler, SlotStats};
use sr_daemon::engine::Engine;
use sr_daemon::service;
use sr_linux::model::{Interface, RoutePlan};
use sr_platform::Pinned;
use sr_proxy::dial::{PlatformDialer, UpstreamTable};
use sr_proxy::server::Proxy;

const ROUND: Duration = Duration::from_secs(2);

pub struct Snapshot {
    pub stats: Vec<SlotStats>,
    pub plan: RoutePlan,
    pub interfaces: Vec<Interface>,
    pub error: Option<String>,
}

struct ProxyRun {
    stop: Arc<AtomicBool>,
    listen: String,
}

pub struct Backend {
    rx: Receiver<Snapshot>,
    scheduler: Arc<Mutex<Scheduler>>,
    pinned: Arc<Pinned>,
    upstreams: UpstreamTable,
    proxy: Option<ProxyRun>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Backend {
    pub fn start(ctx: egui::Context) -> Self {
        let mut engine = Engine::new(Arc::new(SystemClock::new()), 0x5eed);
        let scheduler = Arc::clone(&engine.scheduler);
        let pinned = Arc::clone(&engine.pinned);
        let upstreams = Arc::clone(&engine.upstreams);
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
            upstreams,
            proxy: None,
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
        let proxy = Arc::new(Proxy::new(
            Arc::clone(&self.scheduler),
            Arc::new(PlatformDialer::new(
                Arc::clone(&self.pinned),
                Arc::clone(&self.upstreams),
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
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.stop_proxy();
    }
}
