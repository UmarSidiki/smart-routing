//! Everything the window talks to: the background service over its control socket when it runs,
//! otherwise an engine in this process for the local proxy only. The UI never blocks on either;
//! it reads snapshots from a channel.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use eframe::egui;
use sr_api::{Client, Request, Snapshot};
use sr_core::clock::SystemClock;
use sr_core::scheduler::Scheduler;
use sr_daemon::engine::Engine;
use sr_daemon::service;
use sr_linux::model::RoutePlan;
use sr_platform::Pinned;
use sr_proxy::dial::{PlatformDialer, UpstreamTable};
use sr_proxy::server::Proxy;

const ROUND: Duration = Duration::from_secs(2);

struct ProxyRun {
    stop: Arc<AtomicBool>,
    listen: String,
}

enum Kind {
    Service {
        client: Client,
        last_proxy: Option<String>,
    },
    Embedded {
        scheduler: Arc<Mutex<Scheduler>>,
        pinned: Arc<Pinned>,
        upstreams: UpstreamTable,
        proxy: Option<ProxyRun>,
    },
}

pub struct Backend {
    rx: Receiver<Snapshot>,
    kind: Kind,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Backend {
    pub fn start(ctx: egui::Context) -> Self {
        if let Some(client) = Client::connect_default() {
            let worker = client.clone();
            let (tx, rx) = mpsc::channel();
            thread::spawn(move || loop {
                let snap = worker.call(&Request::Snapshot).map_or_else(
                    |e| Snapshot {
                        service: true,
                        error: Some(format!("The background service stopped answering: {e}")),
                        ..Snapshot::default()
                    },
                    |r| {
                        r.snapshot.unwrap_or_else(|| Snapshot {
                            service: true,
                            ..Snapshot::default()
                        })
                    },
                );
                if tx.send(snap).is_err() {
                    return;
                }
                ctx.request_repaint();
                thread::sleep(ROUND);
            });
            return Self {
                rx,
                kind: Kind::Service {
                    client,
                    last_proxy: None,
                },
            };
        }
        let mut engine = Engine::new(Arc::new(SystemClock::new()), 0x5eed);
        let scheduler = Arc::clone(&engine.scheduler);
        let pinned = Arc::clone(&engine.pinned);
        let upstreams = Arc::clone(&engine.upstreams);
        let (tx, rx) = mpsc::channel();
        let worker_pinned = Arc::clone(&pinned);
        let worker_sched = Arc::clone(&scheduler);
        // Probing blocks for seconds, so rounds run on their own thread.
        thread::spawn(move || loop {
            let (plan, error) = match service::run_once(&mut engine, false, None) {
                Ok(round) => (round.plan, None),
                Err(e) => (RoutePlan::default(), Some(e)),
            };
            let stats = lock(&worker_sched).snapshot();
            let interfaces = worker_pinned.platform().interfaces().unwrap_or_default();
            let snap = Snapshot::from_parts(&stats, plan, interfaces, error);
            if tx.send(snap).is_err() {
                return;
            }
            ctx.request_repaint();
            thread::sleep(ROUND);
            engine.tick(ROUND.as_secs_f64());
        });
        Self {
            rx,
            kind: Kind::Embedded {
                scheduler,
                pinned,
                upstreams,
                proxy: None,
            },
        }
    }

    /// Take whatever the worker produced since the last frame.
    pub fn poll(&mut self) -> Vec<Snapshot> {
        let snaps: Vec<Snapshot> = self.rx.try_iter().collect();
        if let Kind::Service { last_proxy, .. } = &mut self.kind {
            if let Some(snap) = snaps.last() {
                *last_proxy = snap.proxy_listen.clone();
            }
        }
        snaps
    }

    pub fn proxy_listen(&self) -> Option<&str> {
        match &self.kind {
            Kind::Service { last_proxy, .. } => last_proxy.as_deref(),
            Kind::Embedded { proxy, .. } => proxy.as_ref().map(|p| p.listen.as_str()),
        }
    }

    pub fn start_proxy(&mut self, listen: &str) -> Result<(), String> {
        match &mut self.kind {
            Kind::Service {
                client, last_proxy, ..
            } => {
                let reply = client
                    .call(&Request::SetProxy {
                        on: true,
                        listen: Some(listen.to_owned()),
                    })
                    .map_err(|e| e.to_string())?;
                if !reply.ok {
                    return Err(reply
                        .error
                        .unwrap_or_else(|| "the service refused to start the proxy".into()));
                }
                *last_proxy = Some(listen.to_owned());
                Ok(())
            }
            Kind::Embedded {
                scheduler,
                pinned,
                upstreams,
                proxy,
            } => {
                if proxy.is_some() {
                    return Ok(());
                }
                let listener = TcpListener::bind(listen)
                    .map_err(|e| format!("cannot listen on {listen}: {e}"))?;
                let server = Arc::new(Proxy::new(
                    Arc::clone(scheduler),
                    Arc::new(PlatformDialer::new(
                        Arc::clone(pinned),
                        Arc::clone(upstreams),
                    )),
                    Duration::from_secs(8),
                ));
                let stop = Arc::new(AtomicBool::new(false));
                let flag = Arc::clone(&stop);
                thread::spawn(move || server.serve_until(listener, &flag));
                *proxy = Some(ProxyRun {
                    stop,
                    listen: listen.to_owned(),
                });
                Ok(())
            }
        }
    }

    pub fn reset_usage(&mut self, link: &str) -> Result<(), String> {
        match &mut self.kind {
            Kind::Service { client, .. } => {
                let reply = client
                    .call(&Request::ResetUsage {
                        link: link.to_owned(),
                    })
                    .map_err(|e| e.to_string())?;
                if reply.ok {
                    Ok(())
                } else {
                    Err(reply
                        .error
                        .unwrap_or_else(|| "the service refused the reset".into()))
                }
            }
            Kind::Embedded { .. } => Ok(()),
        }
    }

    pub fn stop_proxy(&mut self) {
        match &mut self.kind {
            Kind::Service {
                client, last_proxy, ..
            } => {
                let _ = client.call(&Request::SetProxy {
                    on: false,
                    listen: None,
                });
                *last_proxy = None;
            }
            Kind::Embedded { proxy, .. } => {
                if let Some(p) = proxy.take() {
                    p.stop.store(true, Ordering::Relaxed);
                    if let Ok(addr) = p.listen.parse() {
                        sr_proxy::server::wake(addr);
                    }
                }
            }
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.stop_proxy();
    }
}
