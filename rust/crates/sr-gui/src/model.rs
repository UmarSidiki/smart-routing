//! What the pages share: the backend, the config, the latest snapshot and speed history.

use std::collections::{HashMap, VecDeque};

use eframe::egui;
use sr_api::Snapshot;
use sr_linux::model::Interface;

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
    pub fn new(ctx: egui::Context) -> Self {
        let mut backend = Backend::start(ctx.clone());
        let store = Store::load();
        if store.config.proxy_autostart {
            // A busy port only leaves the proxy stopped; the Proxy page shows the reason.
            let _ = backend.start_proxy(&store.config.proxy_listen);
        }
        Self {
            backend,
            store,
            snapshot: None,
            feed: Feed::default(),
            speed: Shared::default(),
            health: Shared::default(),
            fix: Shared::default(),
            phones: Shared::default(),
            ctx,
            history: HashMap::new(),
        }
    }

    /// Take in whatever the engine thread produced since the last frame.
    pub fn refresh(&mut self) {
        for snap in self.backend.poll() {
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

    pub fn series(&self, name: &str) -> Option<&Series> {
        self.history.get(name)
    }

    pub fn interface(&self, name: &str) -> Option<&Interface> {
        self.snapshot
            .as_ref()?
            .interfaces
            .iter()
            .find(|i| i.name == name)
    }

    pub fn link_names(&self) -> Vec<String> {
        self.snapshot.as_ref().map_or_else(Vec::new, |s| {
            s.stats
                .iter()
                .filter(|s| s.present)
                .map(|s| s.name.clone())
                .collect()
        })
    }
}
