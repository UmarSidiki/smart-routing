//! What the pages share: the backend, the config, the latest snapshot and speed history.

use std::collections::{HashMap, VecDeque};

use eframe::egui;
use sr_api::Snapshot;

use crate::backend::Backend;
use crate::events::Feed;
use crate::jobs::{Health, Shared};
use crate::notify;
use crate::store::Store;
use crate::view::mbit;
use sr_dl::speedtest::Report;

/// 2 s per sample, so this is about three minutes.
const HISTORY: usize = 90;
/// Key under which the sum over all links is kept.
pub const TOTAL: &str = "";

#[derive(Default)]
pub struct Series {
    pub down: VecDeque<f32>,
    pub up: VecDeque<f32>,
}

impl Series {
    fn push(&mut self, down: f32, up: f32) {
        for (q, v) in [(&mut self.down, down), (&mut self.up, up)] {
            if q.len() == HISTORY {
                q.pop_front();
            }
            q.push_back(v);
        }
    }
}

pub struct Model {
    pub backend: Backend,
    demo: bool,
    pub store: Store,
    pub snapshot: Option<Snapshot>,
    pub feed: Feed,
    pub speed: Shared<Report>,
    pub health: Shared<Health>,
    pub fix: Shared<String>,
    pub phones: Shared<Vec<sr_proxy::discover::Found>>,
    pub ctx: egui::Context,
    history: HashMap<String, Series>,
}

impl Model {
    pub fn new(ctx: egui::Context, demo: bool) -> Self {
        let mut backend = if demo {
            Backend::demo(ctx.clone())
        } else {
            Backend::start(ctx.clone())
        };
        let store = if demo { Store::demo() } else { Store::load() };
        if !demo && store.config.proxy_autostart {
            // A busy port only leaves the proxy stopped; the Proxy page shows the reason.
            let _ = backend.start_proxy(&store.config.proxy_listen);
        }
        let mut model = Self {
            backend,
            demo,
            store,
            snapshot: None,
            feed: Feed::default(),
            speed: Shared::default(),
            health: Shared::default(),
            fix: Shared::default(),
            phones: Shared::default(),
            ctx,
            history: HashMap::new(),
        };
        if demo {
            model.seed_demo_history();
            model.seed_demo_health();
        }
        model
    }

    fn seed_demo_health(&mut self) {
        use sr_linux::model::Interface;
        let iface = |name: &str, ip: &str| Interface {
            name: name.into(),
            state: "UP".into(),
            ipv4: vec![ip.into()],
            gateway: Some("192.168.1.1".into()),
            candidate: true,
            ..Interface::default()
        };
        let mut vpn = iface("sr0", "198.18.0.1");
        vpn.candidate = false;
        vpn.tun = true;
        let facts = sr_diag::Facts {
            interfaces: vec![
                iface("wlan0", "192.168.18.10"),
                iface("eno1", "10.0.0.20"),
                vpn,
            ],
            ip_found: true,
            has_systemd: true,
            service_installed: true,
            service_active: Some(true),
            config_found: true,
            version: env!("CARGO_PKG_VERSION").into(),
            os: "linux".into(),
            hash_v4: Some("1".into()),
            hash_v6: Some("1".into()),
            service_version: Some(env!("CARGO_PKG_VERSION").into()),
            secrets: Vec::new(),
            vpn_mode: true,
            legacy_scripts: false,
            legacy_service: false,
            is_root: false,
        };
        let mut checks = sr_diag::run_checks(&facts);
        checks.push(sr_diag::Check {
            name: "Phone proxy",
            level: sr_diag::Level::Warn,
            detail: "Pixel 8 proxy is not answering; it is resting and will be retried.".into(),
            fix: "Check that the proxy app is running on the phone, then restart the service."
                .into(),
            action: Some(sr_diag::Fix::RestartService),
        });
        *self.health.lock().unwrap_or_else(|e| e.into_inner()) =
            crate::jobs::Job::Done(crate::jobs::Health {
                facts,
                checks,
                log: String::new(),
            });
    }

    fn seed_demo_history(&mut self) {
        let links = [
            ("wlan0", 43.2f32, 0.17f32),
            ("eno1", 16.8, 0.20),
            ("enp5s0f3u1i1", 6.6, 0.18),
            ("Pixel 8 proxy", 2.9, 0.25),
        ];
        let mut total = Series::default();
        for (name, base, up_factor) in links {
            let mut series = Series::default();
            for i in 0..HISTORY {
                let wave = (i as f32 * 0.28).sin() * 0.25 + 0.75;
                let down = base * wave;
                let up = base * up_factor * wave;
                series.push(down, up);
            }
            self.history.insert(name.to_owned(), series);
        }
        for i in 0..HISTORY {
            let wave = (i as f32 * 0.28).sin() * 0.25 + 0.75;
            total.push(69.5 * wave, 12.3 * wave);
        }
        self.history.insert(TOTAL.to_owned(), total);
    }

    /// Take in whatever the engine thread produced since the last frame.
    pub fn refresh(&mut self) {
        for snap in self.backend.poll() {
            if !self.demo {
                let (mut down, mut up) = (0.0, 0.0);
                for s in snap.stats.iter().filter(|s| s.present) {
                    let (d, u) = (mbit(s.rate_in) as f32, mbit(s.rate_out) as f32);
                    self.history.entry(s.name.clone()).or_default().push(d, u);
                    down += d;
                    up += u;
                }
                self.history
                    .entry(TOTAL.to_owned())
                    .or_default()
                    .push(down, up);
            }
            self.store.ensure_links(
                snap.stats
                    .iter()
                    .filter(|s| s.present)
                    .map(|s| s.name.as_str()),
            );
            let at = chrono::Local::now().format("%H:%M:%S").to_string();
            for e in self.feed.observe(&at, &snap.stats) {
                if self.store.config.notifications {
                    notify::send(&e);
                }
            }
            self.snapshot = Some(snap);
        }
    }

    pub fn is_demo(&self) -> bool {
        self.demo
    }

    /// The sharing mode now: what the service reports, else the config.
    pub fn mode(&self) -> sr_config::SharingMode {
        self.snapshot
            .as_ref()
            .filter(|s| s.service)
            .map_or(self.store.config.mode, |s| s.mode)
    }

    /// Switch Off, Route or VPN. The service saves it itself; without one the config is saved here.
    pub fn set_mode(&mut self, mode: sr_config::SharingMode) {
        match self.backend.set_mode(mode) {
            Ok(saved) => {
                self.store.config.mode = mode;
                if !saved {
                    self.store.save();
                }
            }
            Err(e) => self.store.message = Some(Err(e)),
        }
    }

    pub fn series(&self, name: &str) -> Option<&Series> {
        self.history.get(name)
    }

    pub fn link_names(&self) -> Vec<String> {
        self.snapshot
            .as_ref()
            .map_or_else(Vec::new, crate::view::speedtest_names)
    }
}
