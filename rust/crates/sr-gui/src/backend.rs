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
        /// Asks the worker for a snapshot now instead of at the end of its wait.
        poke: mpsc::Sender<()>,
    },
    Embedded {
        scheduler: Arc<Mutex<Scheduler>>,
        pinned: Arc<Pinned>,
        upstreams: UpstreamTable,
        proxy: Option<ProxyRun>,
    },
    /// `--demo`: one hand-made snapshot, nothing real is touched.
    Demo,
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
            let (poke, poked) = mpsc::channel::<()>();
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
                match poked.recv_timeout(ROUND) {
                    // A change was just sent: give the service a moment to act on it.
                    Ok(()) => thread::sleep(Duration::from_millis(250)),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            });
            return Self {
                rx,
                kind: Kind::Service {
                    client,
                    last_proxy: None,
                    poke,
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
            let (plan, proxies, error) = match service::run_once(&mut engine, false, None) {
                Ok(round) => (round.plan, round.proxy_status, None),
                Err(e) => (RoutePlan::default(), Vec::new(), Some(e)),
            };
            let stats = lock(&worker_sched).snapshot();
            let interfaces = worker_pinned.platform().interfaces().unwrap_or_default();
            let mut snap = Snapshot::from_parts(&stats, plan, interfaces, error);
            snap.proxies = proxies;
            snap.online = !snap.plan.uplinks.is_empty();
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

    /// A window full of example data for screenshots and trying the layout.
    pub fn demo(ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(demo_snapshot());
        ctx.request_repaint();
        Self {
            rx,
            kind: Kind::Demo,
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

    /// True when this window talks to the background service (not its own engine or demo data).
    pub fn on_service(&self) -> bool {
        matches!(self.kind, Kind::Service { .. })
    }

    pub fn proxy_listen(&self) -> Option<&str> {
        match &self.kind {
            Kind::Service { last_proxy, .. } => last_proxy.as_deref(),
            Kind::Embedded { proxy, .. } => proxy.as_ref().map(|p| p.listen.as_str()),
            Kind::Demo => Some("127.0.0.1:1080"),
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
            Kind::Demo => Ok(()),
        }
    }

    /// Ask the service to switch modes. `Ok(true)` when the service saved it; `Ok(false)` when
    /// there is no service and the caller saves the config itself.
    pub fn set_mode(&mut self, mode: sr_config::SharingMode) -> Result<bool, String> {
        match &mut self.kind {
            Kind::Service { client, poke, .. } => {
                let reply = client
                    .call(&Request::SetMode { mode })
                    .map_err(|e| e.to_string())?;
                let _ = poke.send(());
                if reply.ok {
                    Ok(true)
                } else {
                    Err(reply
                        .error
                        .unwrap_or_else(|| "the service refused the change".into()))
                }
            }
            Kind::Embedded { .. } | Kind::Demo => Ok(false),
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
            Kind::Embedded { .. } | Kind::Demo => Ok(()),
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
            Kind::Demo => {}
        }
    }
}

fn demo_snapshot() -> Snapshot {
    use sr_api::{AllowanceView, LinkSnapshot};
    use sr_core::allowance::Period;
    use sr_core::scheduler::LinkState;
    use sr_linux::model::Interface;

    let link = |name: &str,
                display: &str,
                color: &str,
                network: Option<&str>,
                phone: bool,
                wireless: bool,
                product: Option<&str>,
                rate_in: f64,
                rate_out: f64,
                bytes_in: u64,
                allowance: Option<AllowanceView>| LinkSnapshot {
        name: name.into(),
        display_name: Some(display.into()),
        network: network.map(Into::into),
        color: Some(color.into()),
        product: product.map(Into::into),
        wireless,
        state: [LinkState::Up; 2],
        weight: [1.0; 2],
        peak: [rate_in, rate_out],
        present: true,
        usable: true,
        active: 4,
        total: 120,
        failed: 1,
        bytes_in,
        bytes_out: bytes_in / 8,
        rate_in,
        rate_out,
        limit_mbit: 0.0,
        phone,
        cooling: false,
        allowance,
    };
    let interfaces = vec![
        Interface {
            name: "wlan0".into(),
            state: "UP".into(),
            ipv4: vec!["192.168.18.10".into()],
            gateway: Some("192.168.18.1".into()),
            candidate: true,
            wireless: true,
            ..Interface::default()
        },
        Interface {
            name: "eno1".into(),
            state: "UP".into(),
            ipv4: vec!["10.0.0.20".into()],
            gateway: Some("10.0.0.1".into()),
            candidate: true,
            ..Interface::default()
        },
        Interface {
            name: "usb0".into(),
            state: "UP".into(),
            ipv4: vec!["10.180.39.186".into()],
            gateway: Some("10.180.39.216".into()),
            candidate: true,
            phone: true,
            product: Some("My phone".into()),
            ..Interface::default()
        },
        Interface {
            name: "sr0".into(),
            state: "UP".into(),
            ipv4: vec!["198.18.0.1".into()],
            tun: true,
            ..Interface::default()
        },
    ];
    Snapshot {
        service: true,
        version: env!("CARGO_PKG_VERSION").into(),
        mode: sr_config::SharingMode::Vpn,
        online: true,
        proxy_listen: Some("127.0.0.1:1080".into()),
        stats: vec![
            link(
                "wlan0",
                "Home Wi-Fi",
                "teal",
                Some("Home-5G"),
                false,
                true,
                None,
                5_400_000.0,
                900_000.0,
                9_800_000_000,
                Some(AllowanceView {
                    gb: 20.0,
                    period: Period::Week,
                    used: 3_200_000_000,
                    fraction: 0.16,
                    blocked: false,
                }),
            ),
            link(
                "eno1",
                "Office cable",
                "steel",
                Some("Wired connection 1"),
                false,
                false,
                None,
                2_100_000.0,
                400_000.0,
                4_100_000_000,
                None,
            ),
            link(
                "usb0",
                "My phone",
                "amber",
                Some("usb:demo"),
                true,
                false,
                Some("My phone"),
                820_000.0,
                150_000.0,
                1_400_000_000,
                None,
            ),
            link(
                "Phone proxy",
                "Phone proxy",
                "amber",
                Some("usb:demo"),
                true,
                false,
                Some("My phone"),
                360_000.0,
                90_000.0,
                640_000_000,
                None,
            ),
        ],
        interfaces,
        plan: RoutePlan::default(),
        error: None,
        proxies: vec![sr_api::ProxyStatus {
            name: "Phone proxy".into(),
            find: sr_api::ProxyFind::Found {
                network: "usb:demo".into(),
                addr: "10.180.39.216:1080".parse().expect("valid address"),
                adapter: "usb0".into(),
            },
            checked: sr_daemon::service::unix_now(),
        }],
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.stop_proxy();
    }
}
