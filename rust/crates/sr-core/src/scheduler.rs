//! Adaptive flow scheduler, ported from net-merge's `sched.go`.
//!
//! Spreads new flows over the links that are up using a weighted least-busy choice per address
//! family. In automatic mode the weights follow smoothed throughput estimates; in static mode
//! they are the person's shares and the choice is least-open-flows. Health, IPv6 policy, phone
//! standby/cool-down, speed caps and game-mode stickiness live in the same state so one tick
//! sees a consistent picture.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Arc;

use crate::clock::Clock;
use crate::family::{Family, PerFamily};
use crate::limits::{Direction, Limits, BYTES_PER_MBIT};
use crate::rng::Rng;

pub const FLOW_IDLE_AFTER: f64 = 2.0;
pub const MIN_MEASURED_PEAK: f64 = 50_000.0;
pub const MIN_WEIGHT: f64 = 0.5;
pub const PROBE_EVERY_UP: f64 = 15.0;
pub const PROBE_EVERY_DOWN: f64 = 4.0;
pub const PROBE_EVERY_PHONE: f64 = 120.0;
const TIMED_OUT_MEMORY: f64 = 2.0 * PROBE_EVERY_UP;
const STANDBY_FLOWS: u32 = 3;
const STANDBY_RATE: f64 = 125_000.0;
const COOL_AFTER: f64 = 180.0;
const COOL_RESUME: f64 = 90.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkState {
    Unknown,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum V6Mode {
    Auto,
    On,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SlotId(pub u32);

/// A link as discovered on the host.
#[derive(Clone, Debug)]
pub struct NicSpec {
    pub name: String,
    pub index: u32,
    pub ip4: Option<IpAddr>,
    pub ip6: Option<IpAddr>,
    pub weight: f64,
    pub phone: bool,
    /// False when the person switched the connection off (or, later, its allowance ran out):
    /// it stays visible but gets no new flows and is not probed.
    pub usable: bool,
}

/// Reads a link's cumulative (rx, tx) byte counters, or `None` if it cannot be read.
pub trait LinkCounters: FnMut(&str, u32) -> Option<(u64, u64)> {}
impl<T: FnMut(&str, u32) -> Option<(u64, u64)>> LinkCounters for T {}

/// Handle for one scheduled flow. Give it back with [`Scheduler::release`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease {
    pub slot: SlotId,
    pub family: Family,
    flow: u64,
}

#[derive(Clone, Debug, Default)]
struct Flow {
    bytes: u64,
    last: u64,
    idle: f64,
}

#[derive(Clone, Debug)]
struct FamilyState {
    weight: f64,
    state: LinkState,
    last_probe: f64,
    suspect: bool,
    timed_out: f64,
    suspect_wait: f64,
    recheck: bool,
    probed_suspect: bool,
    peak: f64,
    down_until: f64,
    flows: HashMap<u64, Flow>,
    bytes_in: u64,
    bytes_out: u64,
    last_in: u64,
    last_out: u64,
    rate_in: f64,
    rate_out: f64,
}

impl FamilyState {
    fn new(weight: f64) -> Self {
        Self {
            weight,
            state: LinkState::Unknown,
            last_probe: 0.0,
            suspect: false,
            timed_out: 0.0,
            suspect_wait: 0.0,
            recheck: false,
            probed_suspect: false,
            peak: 0.0,
            down_until: 0.0,
            flows: HashMap::new(),
            bytes_in: 0,
            bytes_out: 0,
            last_in: 0,
            last_out: 0,
            rate_in: 0.0,
            rate_out: 0.0,
        }
    }

    fn busy(&self) -> u32 {
        self.flows
            .values()
            .filter(|f| f.idle < FLOW_IDLE_AFTER)
            .count() as u32
    }

    fn rate(&self) -> f64 {
        self.rate_in + self.rate_out
    }

    /// Real traffic is flowing in, or out with the link still hearing back.
    fn carrying(&self, link_rate_in: f64) -> bool {
        self.rate_in >= MIN_MEASURED_PEAK
            || (self.rate_out >= MIN_MEASURED_PEAK && link_rate_in >= self.rate_out / 100.0)
    }

    fn busy_carrying(&self, link_rate_in: f64) -> bool {
        self.rate() >= MIN_MEASURED_PEAK || self.carrying(link_rate_in)
    }
}

#[derive(Clone, Debug)]
struct Slot {
    id: SlotId,
    name: String,
    index: u32,
    ip: PerFamily<Option<IpAddr>>,
    phone: bool,
    present: bool,
    usable: bool,
    fam: [FamilyState; 2],
    total: u64,
    failed: u64,
    link_in: u64,
    link_out: u64,
    link_primed: bool,
    link_rate_in: f64,
    link_rate_out: f64,
    heat: f64,
    cooling: bool,
}

impl Slot {
    fn usable_for(&self, f: Family) -> bool {
        self.present && self.usable && self.ip[f].is_some()
    }

    fn live(&self, f: Family) -> bool {
        self.ip[f].is_some() && self.fam[f.idx()].state != LinkState::Down
    }

    fn total_rate(&self) -> f64 {
        self.fam[0].rate() + self.fam[1].rate()
    }

    fn busy_all(&self) -> u32 {
        self.fam[0].busy() + self.fam[1].busy()
    }
}

/// Read-only view of one link for the GUI and CLI.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotStats {
    pub name: String,
    pub state: [LinkState; 2],
    pub weight: [f64; 2],
    pub peak: [f64; 2],
    pub present: bool,
    /// Taking part in sharing (switched on and within its allowance).
    pub usable: bool,
    pub active: u32,
    pub total: u64,
    pub failed: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub rate_in: f64,
    pub rate_out: f64,
    pub limit_mbit: f64,
    pub phone: bool,
    pub cooling: bool,
}

#[derive(Default)]
struct App {
    sockets: u32,
    playing: Option<SlotId>,
}

pub struct Settings {
    pub auto: bool,
    pub game_mode: bool,
    pub phone_cooling: bool,
    pub cool_mbit: f64,
    pub v6: V6Mode,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto: true,
            game_mode: false,
            phone_cooling: false,
            cool_mbit: 20.0,
            v6: V6Mode::Auto,
        }
    }
}

pub struct Scheduler {
    clock: Arc<dyn Clock>,
    rng: Rng,
    slots: Vec<Slot>,
    next_id: u32,
    next_flow: u64,
    apps: HashMap<u16, App>,
    pub settings: Settings,
    pub limits: Limits,
}

impl Scheduler {
    pub fn new(clock: Arc<dyn Clock>, seed: u64, settings: Settings) -> Self {
        let limits = Limits::new(clock.clone());
        Self {
            clock,
            rng: Rng::new(seed),
            slots: Vec::new(),
            next_id: 0,
            next_flow: 0,
            apps: HashMap::new(),
            settings,
            limits,
        }
    }

    fn slot_mut(&mut self, id: SlotId) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.id == id)
    }

    pub fn slot_name(&self, id: SlotId) -> Option<String> {
        self.slots
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.name.clone())
    }

    pub fn slot_ids(&self) -> Vec<SlotId> {
        self.slots.iter().map(|s| s.id).collect()
    }

    pub fn slot_id(&self, name: &str) -> Option<SlotId> {
        self.slots.iter().find(|s| s.name == name).map(|s| s.id)
    }

    /// Sync with the links the host currently has. Known links keep their measurements; a link
    /// whose address changed starts over; a vanished link lingers only while flows still use it.
    pub fn update(&mut self, nics: &[NicSpec]) {
        for s in &mut self.slots {
            s.present = false;
        }
        let auto = self.settings.auto;
        for n in nics {
            let ip = PerFamily([n.ip4, n.ip6]);
            if let Some(s) = self.slots.iter_mut().find(|s| s.name == n.name) {
                s.present = true;
                s.usable = n.usable;
                s.phone = n.phone;
                s.index = n.index;
                for f in Family::ALL {
                    let fs = &mut s.fam[f.idx()];
                    if !auto {
                        fs.weight = n.weight;
                    }
                    if s.ip[f] != ip[f] {
                        fs.state = LinkState::Unknown;
                        fs.last_probe = 0.0;
                        fs.down_until = 0.0;
                        fs.suspect_wait = 0.0;
                        fs.peak = 0.0;
                        if auto {
                            fs.weight = 1.0;
                        }
                    }
                }
                s.ip = ip;
                continue;
            }
            let id = SlotId(self.next_id);
            self.next_id += 1;
            self.slots.push(Slot {
                id,
                name: n.name.clone(),
                index: n.index,
                ip,
                phone: n.phone,
                present: true,
                usable: n.usable,
                fam: [FamilyState::new(n.weight), FamilyState::new(n.weight)],
                total: 0,
                failed: 0,
                link_in: 0,
                link_out: 0,
                link_primed: false,
                link_rate_in: 0.0,
                link_rate_out: 0.0,
                heat: 0.0,
                cooling: false,
            });
        }
        self.slots
            .retain(|s| s.present || s.fam.iter().any(|f| !f.flows.is_empty()));
    }

    // ---- choosing a link ----

    /// Pick the link for a new flow, or `None` if nothing can carry it. `skip` excludes links a
    /// retry already failed on; `app_port` enables game-mode stickiness.
    pub fn acquire(
        &mut self,
        family: Family,
        skip: &[SlotId],
        app_port: Option<u16>,
    ) -> Option<Lease> {
        self.acquire_app(family, skip, app_port, None, None)
    }

    /// Like [`Scheduler::acquire`], but for an app with a rule: only the named connections may
    /// carry it, and `backup` is used when all of them are down or missing.
    pub fn acquire_app(
        &mut self,
        family: Family,
        skip: &[SlotId],
        app_port: Option<u16>,
        allowed: Option<&HashSet<String>>,
        backup: Option<&str>,
    ) -> Option<Lease> {
        let now = self.clock.now();
        let mut tiers: [Vec<usize>; 3] = Default::default();
        for (i, s) in self.slots.iter().enumerate() {
            if !s.usable_for(family) || skip.contains(&s.id) {
                continue;
            }
            let fs = &s.fam[family.idx()];
            let tier = if now < fs.down_until || fs.state == LinkState::Down {
                2
            } else if fs.state == LinkState::Up {
                0
            } else {
                1
            };
            tiers[tier].push(i);
        }
        let backup_idx = backup.and_then(|name| {
            self.slots
                .iter()
                .position(|s| s.name == name && s.usable_for(family) && !skip.contains(&s.id))
        });
        let chosen_pool = if allowed.is_some() {
            for tier in &mut tiers {
                tier.retain(|i| allowed.is_some_and(|a| a.contains(&self.slots[*i].name)));
            }
            if !tiers[0].is_empty() {
                Some(tiers[0].clone())
            } else if !tiers[1].is_empty() {
                Some(tiers[1].clone())
            } else if backup_idx.is_some() {
                backup_idx.map(|i| vec![i])
            } else {
                Some(tiers[2].clone()).filter(|t| !t.is_empty())
            }
        } else {
            tiers.into_iter().find(|t| !t.is_empty())
        };
        let mut pool = chosen_pool?;

        let mut chosen = None;
        if self.settings.game_mode {
            if let Some(p) = app_port {
                let playing = self.apps.get(&p).and_then(|a| a.playing);
                chosen = pool
                    .iter()
                    .copied()
                    .find(|&i| Some(self.slots[i].id) == playing);
            }
        }
        let idx = match chosen {
            Some(i) => i,
            None => {
                if self.settings.game_mode {
                    let free: Vec<usize> = pool
                        .iter()
                        .copied()
                        .filter(|&i| !self.game_active(self.slots[i].id))
                        .collect();
                    if !free.is_empty() {
                        pool = free;
                    }
                }
                let pool = self.standby(&pool, family);
                self.least_loaded(&pool, family)?
            }
        };

        self.next_flow += 1;
        let flow = self.next_flow;
        let s = &mut self.slots[idx];
        s.fam[family.idx()].flows.insert(flow, Flow::default());
        s.total += 1;
        Some(Lease {
            slot: s.id,
            family,
            flow,
        })
    }

    fn least_loaded(&mut self, pool: &[usize], family: Family) -> Option<usize> {
        if pool.is_empty() {
            return None;
        }
        let start = self.rng.below(pool.len());
        let mut best: Option<(usize, f64)> = None;
        for k in 0..pool.len() {
            let i = pool[(start + k) % pool.len()];
            let fs = &self.slots[i].fam[family.idx()];
            let load = if self.settings.auto {
                fs.busy()
            } else {
                fs.flows.len() as u32
            };
            let score = (load as f64 + 1.0) / fs.weight.max(f64::EPSILON);
            if best.is_none_or(|(_, b)| score < b) {
                best = Some((i, score));
            }
        }
        best.map(|(i, _)| i)
    }

    /// Keep new flows off phones while the other links are at least as fast and have room.
    fn standby(&self, pool: &[usize], family: Family) -> Vec<usize> {
        let mut phone_peak = 0.0f64;
        let mut phones = 0;
        for &i in pool {
            let s = &self.slots[i];
            if s.phone {
                phone_peak = phone_peak.max(s.fam[family.idx()].peak);
                phones += 1;
            }
        }
        if phones == 0 || phones == pool.len() || phone_peak < MIN_MEASURED_PEAK {
            return pool.to_vec();
        }
        let others: Vec<usize> = pool
            .iter()
            .copied()
            .filter(|&i| !self.slots[i].phone && self.slots[i].fam[family.idx()].peak >= phone_peak)
            .collect();
        let busy: u32 = others.iter().map(|&i| self.slots[i].busy_all()).sum();
        let rate: f64 = others.iter().map(|&i| self.slots[i].total_rate()).sum();
        if others.is_empty() || busy >= STANDBY_FLOWS || rate >= STANDBY_RATE {
            pool.to_vec()
        } else {
            others
        }
    }

    pub fn release(&mut self, lease: Lease) {
        if let Some(s) = self.slot_mut(lease.slot) {
            s.fam[lease.family.idx()].flows.remove(&lease.flow);
        }
        self.slots
            .retain(|s| s.present || s.fam.iter().any(|f| !f.flows.is_empty()));
    }

    /// Account bytes moved by a flow.
    pub fn record(&mut self, lease: Lease, dir: Direction, n: u64) {
        let Some(s) = self.slot_mut(lease.slot) else {
            return;
        };
        let fs = &mut s.fam[lease.family.idx()];
        if let Some(flow) = fs.flows.get_mut(&lease.flow) {
            flow.bytes += n;
        }
        match dir {
            Direction::Down => fs.bytes_in += n,
            Direction::Up => fs.bytes_out += n,
        }
    }

    // ---- game mode ----

    /// A UDP socket from `app_port` was opened over `slot`; the first one pins the app to it.
    pub fn track_udp(&mut self, slot: SlotId, app_port: u16) {
        let app = self.apps.entry(app_port).or_default();
        app.sockets += 1;
        app.playing.get_or_insert(slot);
    }

    pub fn untrack_udp(&mut self, app_port: u16) {
        if let Some(app) = self.apps.get_mut(&app_port) {
            app.sockets = app.sockets.saturating_sub(1);
            if app.sockets == 0 {
                self.apps.remove(&app_port);
            }
        }
    }

    fn game_active(&self, id: SlotId) -> bool {
        self.apps.values().any(|a| a.playing == Some(id))
    }

    // ---- health ----

    /// Probes that should run now. Marks them as started so they are not handed out twice.
    pub fn probes_due(&mut self) -> Vec<(SlotId, Family)> {
        let now = self.clock.now();
        let mut due = Vec::new();
        for s in &mut self.slots {
            if !s.present || !s.usable {
                continue;
            }
            let link_in = s.link_rate_in;
            for f in Family::ALL {
                if s.ip[f].is_none() {
                    continue;
                }
                let fs = &mut s.fam[f.idx()];
                let interval = match fs.state {
                    LinkState::Down => PROBE_EVERY_DOWN,
                    _ if s.phone => PROBE_EVERY_PHONE,
                    _ => PROBE_EVERY_UP,
                };
                let forced = fs.state == LinkState::Unknown || fs.suspect || fs.recheck;
                let phone_busy = s.phone && fs.state == LinkState::Up && fs.carrying(link_in);
                if phone_busy || !(forced || now - fs.last_probe >= interval) {
                    continue;
                }
                fs.probed_suspect = fs.suspect || fs.recheck;
                fs.suspect = false;
                fs.recheck = false;
                fs.last_probe = now;
                due.push((s.id, f));
            }
        }
        due
    }

    /// Result of a probe from [`Scheduler::probes_due`].
    pub fn report_probe(&mut self, id: SlotId, family: Family, ok: bool) {
        let now = self.clock.now();
        let Some(s) = self.slot_mut(id) else { return };
        let link_in = s.link_rate_in;
        let fs = &mut s.fam[family.idx()];
        if ok {
            fs.state = LinkState::Up;
            fs.down_until = 0.0;
            Self::suspect_result(fs, true);
        } else if fs.busy_carrying(link_in)
            && (fs.carrying(link_in) || now - fs.timed_out >= TIMED_OUT_MEMORY)
        {
            // Traffic is moving, so a failed probe is probably the probe's fault: look again.
            fs.recheck = true;
            fs.probed_suspect = false;
        } else {
            fs.state = LinkState::Down;
            Self::suspect_result(fs, false);
        }
    }

    fn suspect_result(fs: &mut FamilyState, up: bool) {
        if !std::mem::take(&mut fs.probed_suspect) {
            return;
        }
        fs.suspect_wait = if up {
            PROBE_EVERY_PHONE.min((2.0 * PROBE_EVERY_UP).max(2.0 * fs.suspect_wait))
        } else {
            0.0
        };
    }

    /// A dial through this link failed: keep new flows off it for `cooldown` seconds.
    pub fn report_failure(&mut self, id: SlotId, family: Family, cooldown: f64) {
        let now = self.clock.now();
        if let Some(s) = self.slot_mut(id) {
            s.fam[family.idx()].down_until = now + cooldown;
            s.failed += 1;
        }
    }

    /// A flow on this link timed out: ask for an early probe if the link is not already suspect-waiting.
    pub fn report_timeout(&mut self, id: SlotId, family: Family) {
        let now = self.clock.now();
        if let Some(s) = self.slot_mut(id) {
            let fs = &mut s.fam[family.idx()];
            fs.timed_out = now;
            if fs.state == LinkState::Up
                && now - fs.last_probe >= PROBE_EVERY_UP.max(fs.suspect_wait)
            {
                fs.suspect = true;
            }
        }
    }

    // ---- IPv6 policy ----

    fn v6_usable(&self) -> bool {
        self.slots
            .iter()
            .any(|s| s.present && s.usable && s.live(Family::V6))
    }

    fn v6_covers_all(&self) -> bool {
        let mut any6 = false;
        for s in self.slots.iter().filter(|s| s.present && s.usable) {
            if s.live(Family::V6) {
                any6 = true;
            } else if s.live(Family::V4) {
                return false;
            }
        }
        any6
    }

    /// Whether new IPv6 flows may be balanced. When false, apps fall back to IPv4 so every link is used.
    pub fn v6_allowed(&self) -> bool {
        match self.settings.v6 {
            V6Mode::Off => false,
            V6Mode::On => self.v6_usable(),
            V6Mode::Auto => self.v6_covers_all(),
        }
    }

    // ---- measurement tick ----

    /// Advance measurements by `dt` seconds. `counters` returns a link's (rx, tx) byte totals.
    pub fn tick(&mut self, dt: f64, counters: &mut dyn LinkCounters) {
        if dt <= 0.0 {
            return;
        }
        let now = self.clock.now();
        for s in &mut self.slots {
            match counters(&s.name, s.index) {
                Some((rx, tx)) if s.present => {
                    if s.link_primed && rx >= s.link_in && tx >= s.link_out {
                        s.link_rate_in = (rx - s.link_in) as f64 / dt;
                        s.link_rate_out = (tx - s.link_out) as f64 / dt;
                    }
                    s.link_in = rx;
                    s.link_out = tx;
                    s.link_primed = true;
                }
                _ => {
                    s.link_rate_in = 0.0;
                    s.link_rate_out = 0.0;
                    s.link_primed = false;
                }
            }
            for fs in &mut s.fam {
                for flow in fs.flows.values_mut() {
                    if flow.bytes != flow.last {
                        flow.idle = 0.0;
                    } else {
                        flow.idle += dt;
                    }
                    flow.last = flow.bytes;
                }
            }
        }
        for f in Family::ALL {
            self.measure_family(f, dt, now);
        }
        for i in 0..self.slots.len() {
            self.cool(i, dt);
        }
    }

    fn measure_family(&mut self, f: Family, dt: f64, _now: f64) {
        let (busy_sum, busy_n) = self
            .slots
            .iter()
            .filter(|s| s.usable_for(f))
            .fold((0u32, 0u32), |(sum, n), s| {
                (sum + s.fam[f.idx()].busy(), n + 1)
            });
        let mut idle = Vec::new();
        for (i, s) in self.slots.iter_mut().enumerate() {
            if !s.present || !s.link_primed {
                continue;
            }
            let lim = self.limits.get(&s.name);
            let fs = &mut s.fam[f.idx()];
            fs.rate_in = (fs.bytes_in - fs.last_in) as f64 / dt;
            fs.rate_out = (fs.bytes_out - fs.last_out) as f64 / dt;
            fs.last_in = fs.bytes_in;
            fs.last_out = fs.bytes_out;
            let r = fs.rate();
            let fair_share = busy_n == 0 || fs.busy() * busy_n >= busy_sum;
            if r >= MIN_MEASURED_PEAK && r >= 0.05 * fs.peak && (r >= fs.peak || fair_share) {
                if fs.peak == 0.0 {
                    fs.peak = r;
                } else {
                    let tau = if r >= fs.peak { 2.0 } else { 30.0 };
                    fs.peak += (r - fs.peak) * (1.0 - (-dt / tau).exp());
                }
            } else {
                idle.push(i);
            }
            if lim > 0.0 {
                fs.peak = fs.peak.min(lim * BYTES_PER_MBIT);
            }
        }
        let max_peak = self
            .slots
            .iter()
            .filter(|s| s.usable_for(f))
            .map(|s| s.fam[f.idx()].peak)
            .fold(0.0, f64::max);
        for i in idle {
            let s = &mut self.slots[i];
            let fs = &mut s.fam[f.idx()];
            if s.present && s.ip[f].is_some() && fs.peak > 0.0 {
                fs.peak = (fs.peak * 1.03).min(fs.peak.max(0.5 * max_peak));
            }
        }
        if !self.settings.auto {
            return;
        }
        let live: Vec<usize> = (0..self.slots.len())
            .filter(|&i| self.slots[i].usable_for(f))
            .collect();
        let measured = live
            .iter()
            .all(|&i| self.slots[i].fam[f.idx()].peak >= MIN_MEASURED_PEAK);
        for &i in &live {
            let lim = self.limits.get(&self.slots[i].name);
            let fs = &mut self.slots[i].fam[f.idx()];
            fs.weight = if live.len() < 2 || !measured || max_peak <= 0.0 {
                1.0
            } else {
                let floor = if lim > 0.0 {
                    (lim * BYTES_PER_MBIT / max_peak).clamp(0.05, MIN_WEIGHT)
                } else {
                    MIN_WEIGHT
                };
                (fs.peak / max_peak).max(floor)
            };
        }
    }

    /// Phone cool-down: after sustained heavy use, cap the phone so it does not overheat.
    fn cool(&mut self, i: usize, dt: f64) {
        let (phone_cooling, cool_mbit) = (self.settings.phone_cooling, self.settings.cool_mbit);
        let s = &mut self.slots[i];
        if !s.present || !s.phone || !phone_cooling || cool_mbit <= 0.0 {
            s.heat = 0.0;
            s.cooling = false;
            return;
        }
        let cool_rate = cool_mbit * BYTES_PER_MBIT;
        let rate = s.total_rate().max(s.link_rate_in + s.link_rate_out);
        s.heat = if rate >= 0.8 * cool_rate {
            (s.heat + dt).min(COOL_AFTER)
        } else {
            (s.heat - dt / 2.0).max(0.0)
        };
        if !s.cooling && s.heat >= COOL_AFTER {
            s.cooling = true;
            for fs in &mut s.fam {
                fs.peak = fs.peak.min(cool_rate);
            }
        } else if s.cooling && s.heat <= COOL_RESUME {
            s.cooling = false;
        }
    }

    /// The cap that applies to a link: the person's own cap, or the cool-down cap if that is lower.
    pub fn effective_limit(&self, name: &str, user_cap_mbit: f64) -> f64 {
        let cooling = self.slots.iter().any(|s| s.name == name && s.cooling);
        if cooling && (user_cap_mbit <= 0.0 || self.settings.cool_mbit < user_cap_mbit) {
            self.settings.cool_mbit
        } else {
            user_cap_mbit
        }
    }

    pub fn snapshot(&self) -> Vec<SlotStats> {
        self.slots
            .iter()
            .map(|s| SlotStats {
                name: s.name.clone(),
                state: [s.fam[0].state, s.fam[1].state],
                weight: [s.fam[0].weight, s.fam[1].weight],
                peak: [s.fam[0].peak, s.fam[1].peak],
                present: s.present,
                usable: s.usable,
                active: s.fam.iter().map(|f| f.flows.len() as u32).sum(),
                total: s.total,
                failed: s.failed,
                bytes_in: s.fam[0].bytes_in + s.fam[1].bytes_in,
                bytes_out: s.fam[0].bytes_out + s.fam[1].bytes_out,
                rate_in: s.fam[0].rate_in + s.fam[1].rate_in,
                rate_out: s.fam[0].rate_out + s.fam[1].rate_out,
                limit_mbit: self.limits.get(&s.name),
                phone: s.phone,
                cooling: s.cooling,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
