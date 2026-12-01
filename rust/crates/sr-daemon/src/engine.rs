//! One decision round: discover links, feed the scheduler, probe what is due, build the plan.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};

use sr_core::clock::Clock;
use sr_core::family::Family;
use sr_core::scheduler::{LinkState, NicSpec, Scheduler, Settings};
use sr_linux::model::{Interface, RoutePlan};
use sr_linux::{plan, route_cmd};
use sr_platform::Pinned;

pub struct Engine {
    pub scheduler: Arc<Mutex<Scheduler>>,
    pub pinned: Arc<Pinned>,
    /// Upstream proxies (phones) that take part as extra links.
    proxies: Vec<NicSpec>,
    last_commands: Option<Vec<Vec<String>>>,
}

pub struct Round {
    pub plan: RoutePlan,
    pub commands: Vec<Vec<String>>,
    /// False when the commands equal the previous round's, so nothing needs to run.
    pub changed: bool,
}

fn nic_spec(index: u32, i: &Interface, weight: u32, phone: bool) -> NicSpec {
    NicSpec {
        name: i.name.clone(),
        index,
        ip4: i.ipv4.first().and_then(|a| a.parse().ok()),
        ip6: i.ipv6.first().and_then(|a| a.parse().ok()),
        weight: weight.max(1) as f64,
        phone,
    }
}

fn lock(m: &Mutex<Scheduler>) -> MutexGuard<'_, Scheduler> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    pub fn new(clock: Arc<dyn Clock>, seed: u64) -> Self {
        Self {
            scheduler: Arc::new(Mutex::new(Scheduler::new(clock, seed, Settings::default()))),
            pinned: Arc::new(Pinned::new(sr_platform::host())),
            proxies: Vec::new(),
            last_commands: None,
        }
    }

    /// `probe(iface, family)` reports whether the link reaches the internet.
    pub fn step(
        &mut self,
        interfaces: &[Interface],
        weights: &HashMap<String, u32>,
        health_on: bool,
        probe: &dyn Fn(&str, Family) -> bool,
    ) -> Round {
        let nics: Vec<NicSpec> = interfaces
            .iter()
            .filter(|i| i.candidate && i.is_up() && !i.ipv4.is_empty())
            .enumerate()
            .map(|(n, i)| {
                nic_spec(
                    n as u32,
                    i,
                    weights.get(&i.name).copied().unwrap_or(1),
                    sr_linux::discovery::looks_like_phone(&i.name),
                )
            })
            .chain(self.proxies.iter().enumerate().map(|(n, p)| NicSpec {
                index: 1000 + n as u32,
                weight: weights.get(&p.name).copied().unwrap_or(1).max(1) as f64,
                ..p.clone()
            }))
            .collect();
        let due = {
            let mut sched = lock(&self.scheduler);
            sched.update(&nics);
            sched.probes_due()
        };
        // Probes block for seconds, so the lock is not held while they run.
        for (id, family) in due {
            let name = lock(&self.scheduler).slot_name(id);
            if let Some(name) = name {
                let ok = probe(&name, family);
                lock(&self.scheduler).report_probe(id, family, ok);
            }
        }
        let paused: HashSet<String> = lock(&self.scheduler)
            .snapshot()
            .into_iter()
            .filter(|s| s.present && s.state[Family::V4.idx()] == LinkState::Down)
            .map(|s| s.name)
            .collect();
        let plan = plan::build(interfaces, weights, &paused, health_on);
        let commands = route_cmd::commands(&plan);
        let changed = self.last_commands.as_ref() != Some(&commands);
        self.last_commands = Some(commands.clone());
        Round {
            plan,
            commands,
            changed,
        }
    }

    /// Push the config's settings and speed caps into the shared scheduler.
    pub fn configure(&mut self, config: &sr_config::Config) {
        self.proxies = config
            .proxies
            .iter()
            .map(|p| NicSpec {
                name: p.name.clone(),
                index: 0,
                ip4: Some(p.addr.ip()).filter(IpAddr::is_ipv4),
                ip6: None,
                weight: 1.0,
                phone: true,
            })
            .collect();
        let mut sched = lock(&self.scheduler);
        sched.settings = config.settings();
        sched.limits.set_all(&config.caps());
    }

    /// Advance speed measurements by `dt` seconds using each link's kernel byte counters.
    pub fn tick(&self, dt: f64) {
        let platform = self.pinned.platform();
        let mut sched = lock(&self.scheduler);
        // A proxy has no kernel counters, so its own carried bytes stand in for them.
        let carried: HashMap<String, (u64, u64)> = sched
            .snapshot()
            .into_iter()
            .filter(|s| self.proxies.iter().any(|p| p.name == s.name))
            .map(|s| (s.name, (s.bytes_in, s.bytes_out)))
            .collect();
        sched.tick(dt, &mut |name, _| match carried.get(name) {
            Some(c) => Some(*c),
            None => platform.counters(name),
        });
    }

    /// Forget the last applied commands (after a failed apply) so the next round retries.
    pub fn invalidate(&mut self) {
        self.last_commands = None;
    }
}

#[cfg(test)]
mod tests {
    use sr_core::clock::ManualClock;

    use super::*;

    fn link(name: &str, gw: &str) -> Interface {
        Interface {
            name: name.into(),
            state: "UP".into(),
            ipv4: vec!["10.0.0.2".into()],
            gateway: Some(gw.into()),
            candidate: true,
            ..Default::default()
        }
    }

    fn engine() -> (Engine, ManualClock) {
        let c = ManualClock::default();
        (Engine::new(Arc::new(c.clone()), 1), c)
    }

    #[test]
    fn pauses_a_link_without_internet_and_keeps_the_rest() {
        let (mut e, _) = engine();
        let ls = [link("eno1", "1.1.1.1"), link("wlan0", "2.2.2.2")];
        let r = e.step(&ls, &HashMap::new(), true, &|n, _| n != "wlan0");
        assert_eq!(r.plan.paused, ["wlan0"]);
        assert_eq!(r.plan.uplinks.len(), 1);
    }

    #[test]
    fn a_configured_phone_proxy_is_a_phone_slot_but_never_a_route() {
        let (mut e, _) = engine();
        let cfg = sr_config::Config::parse(
            "[[proxies]]\nname = \"phone\"\naddr = \"192.168.42.129:1080\"\n",
        )
        .unwrap();
        e.configure(&cfg);
        let ls = [link("eno1", "1.1.1.1")];
        let r = e.step(&ls, &HashMap::new(), true, &|_, _| true);
        assert_eq!(r.plan.uplinks.len(), 1);
        let snap = e.scheduler.lock().unwrap().snapshot();
        let phone = snap.iter().find(|s| s.name == "phone").expect("phone slot");
        assert!(phone.phone);
    }

    #[test]
    fn second_identical_round_reports_no_change() {
        let (mut e, _) = engine();
        let ls = [link("eno1", "1.1.1.1"), link("wlan0", "2.2.2.2")];
        assert!(e.step(&ls, &HashMap::new(), true, &|_, _| true).changed);
        assert!(!e.step(&ls, &HashMap::new(), true, &|_, _| true).changed);
        e.invalidate();
        assert!(e.step(&ls, &HashMap::new(), true, &|_, _| true).changed);
    }

    #[test]
    fn a_recovered_link_rejoins_after_the_down_probe_interval() {
        let (mut e, clock) = engine();
        let ls = [link("eno1", "1.1.1.1"), link("wlan0", "2.2.2.2")];
        let up = std::cell::Cell::new(false);
        let probe = |n: &str, _: Family| n != "wlan0" || up.get();
        assert_eq!(
            e.step(&ls, &HashMap::new(), true, &probe)
                .plan
                .uplinks
                .len(),
            1
        );
        up.set(true);
        clock.advance(5.0);
        assert_eq!(
            e.step(&ls, &HashMap::new(), true, &probe)
                .plan
                .uplinks
                .len(),
            2
        );
    }
}
