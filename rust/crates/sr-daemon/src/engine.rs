//! One decision round: discover links, feed the scheduler, probe what is due, build the plan.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use sr_config::SharingMode;
use sr_core::clock::Clock;
use sr_core::family::Family;
use sr_core::scheduler::{LinkState, NicSpec, Scheduler, Settings, V6Mode};
use sr_linux::identity::Identity;
use sr_linux::model::{Interface, RoutePlan, Uplink, V6Policy};
use sr_linux::{plan, route_cmd};
use sr_platform::Pinned;
use sr_proxy::dial::{set_upstreams, UpstreamTable};

pub struct Engine {
    pub scheduler: Arc<Mutex<Scheduler>>,
    pub pinned: Arc<Pinned>,
    /// Phone and other upstream proxies by name, refreshed from the config every round. The
    /// local proxy's dialer reads it, so changes apply without a restart.
    pub upstreams: UpstreamTable,
    /// Upstream proxies (phones) that take part as extra links.
    proxies: Vec<NicSpec>,
    /// The IPv6 setting from the config, used when building the route plan.
    pub v6: V6Mode,
    /// Connections whose data allowance is used up: listed, but no new flows.
    pub blocked: HashSet<String>,
    /// Phone proxies whose quick health check failed three times.
    pub paused_proxies: HashSet<String>,
    /// Route mode's `srp0` adapter is up and can join the multipath route.
    pub srp0_ready: bool,
    /// Off, Route or VPN. Off removes our routes and leaves normal routing.
    pub mode: SharingMode,
    /// App rules resolved to adapter and proxy names, refreshed every round for VPN mode.
    pub app_rules: sr_vpn::AppRules,
    last_commands: Option<Vec<Vec<String>>>,
}

pub struct Round {
    pub plan: RoutePlan,
    pub commands: Vec<Vec<String>>,
    /// False when the commands equal the previous round's, so nothing needs to run.
    pub changed: bool,
    /// Which network each adapter is on, for settings and names.
    pub identity: Identity,
    /// The adapters this round saw.
    pub interfaces: Vec<Interface>,
    /// The phone proxies with their resolved addresses for this round.
    pub proxies: Vec<sr_config::ProxyConfig>,
    /// How each phone proxy was looked for this round.
    pub proxy_status: Vec<sr_api::ProxyStatus>,
}

/// Share 0 means the person switched the connection off: it stays listed but carries nothing.
fn nic_spec(index: u32, i: &Interface, share: u32, phone: bool) -> NicSpec {
    NicSpec {
        name: i.name.clone(),
        index,
        ip4: i.ipv4.first().and_then(|a| a.parse().ok()),
        ip6: i.ipv6.first().and_then(|a| a.parse().ok()),
        weight: share.max(1) as f64,
        phone,
        usable: share > 0,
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
            upstreams: UpstreamTable::default(),
            proxies: Vec::new(),
            v6: V6Mode::Auto,
            blocked: HashSet::new(),
            paused_proxies: HashSet::new(),
            srp0_ready: false,
            // Before a config is read, behave like today: route mode.
            mode: SharingMode::Route,
            app_rules: sr_vpn::AppRules::default(),
            last_commands: None,
        }
    }

    /// `probe(iface, family)` reports whether the link reaches the internet.
    pub fn step(
        &mut self,
        interfaces: &[Interface],
        weights: &HashMap<String, u32>,
        health_on: bool,
        probe: &(dyn Fn(&str, Family) -> bool + Sync),
    ) -> Round {
        let nics: Vec<NicSpec> = interfaces
            .iter()
            .filter(|i| i.candidate && i.is_up() && !i.ipv4.is_empty())
            .enumerate()
            .map(|(n, i)| {
                let mut nic = nic_spec(
                    n as u32,
                    i,
                    weights.get(&i.name).copied().unwrap_or(1),
                    i.phone || sr_linux::discovery::looks_like_phone(&i.name),
                );
                if self.blocked.contains(&i.name) {
                    nic.usable = false;
                }
                nic
            })
            .chain(self.proxies.iter().enumerate().map(|(n, p)| {
                let share = weights.get(&p.name).copied().unwrap_or(1);
                NicSpec {
                    index: 1000 + n as u32,
                    weight: share.max(1) as f64,
                    usable: share > 0
                        && !self.blocked.contains(&p.name)
                        && !self.paused_proxies.contains(&p.name),
                    ..p.clone()
                }
            }))
            .collect();
        let due = {
            let mut sched = lock(&self.scheduler);
            sched.update(&nics);
            sched.probes_due()
        };
        // Probes block for seconds, so they run side by side and the lock is not held.
        let jobs: Vec<(sr_core::scheduler::SlotId, Family, String)> = {
            let sched = lock(&self.scheduler);
            due.into_iter()
                .filter_map(|(id, family)| Some((id, family, sched.slot_name(id)?)))
                .collect()
        };
        let results: Vec<(sr_core::scheduler::SlotId, Family, bool)> = thread::scope(|scope| {
            let handles: Vec<_> = jobs
                .iter()
                .map(|(id, family, name)| {
                    let (id, family) = (*id, *family);
                    scope.spawn(move || (id, family, probe(name, family)))
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        {
            let mut sched = lock(&self.scheduler);
            for (id, family, ok) in results {
                sched.report_probe(id, family, ok);
            }
        }
        let snapshot = lock(&self.scheduler).snapshot();
        let paused: HashSet<String> = snapshot
            .iter()
            .filter(|s| s.present && s.state[Family::V4.idx()] == LinkState::Down)
            .map(|s| s.name.clone())
            .collect();
        let mut plan = plan::build(interfaces, weights, &paused, health_on, self.v6);
        if self.mode == SharingMode::Route && self.srp0_ready {
            if let Some(proxy) = self.proxies.first() {
                // The phone proxy joins the route next to the direct links, with its own share,
                // once its check has passed; while it is off, paused or failing it stays out.
                let working = snapshot.iter().any(|s| {
                    s.name == proxy.name
                        && s.present
                        && s.usable
                        && s.state[Family::V4.idx()] == LinkState::Up
                });
                if working {
                    plan.uplinks.push(Uplink {
                        name: sr_vpn::PHONE_ADAPTER.into(),
                        gateway: None,
                        gateway6: None,
                        weight: weights.get(&proxy.name).copied().unwrap_or(1).max(1),
                    });
                }
            }
        }
        if self.mode != SharingMode::Route {
            // VPN mode has its own /1 and IPv6 routes; Off removes ours and leaves IPv6 alone.
            plan.uplinks.clear();
            plan.paused.clear();
            if self.mode == SharingMode::Off {
                plan.switched_off = interfaces
                    .iter()
                    .filter(|i| i.candidate && i.is_up())
                    .map(|i| i.name.clone())
                    .collect();
                plan.v6 = V6Policy::Leave;
            } else {
                plan.v6 = V6Policy::Unmanaged;
            }
        }
        let commands = route_cmd::commands(&plan);
        let changed = self.last_commands.as_ref() != Some(&commands);
        self.last_commands = Some(commands.clone());
        Round {
            plan,
            commands,
            changed,
            identity: Identity::default(),
            interfaces: interfaces.to_vec(),
            proxies: Vec::new(),
            proxy_status: Vec::new(),
        }
    }

    /// Pause or resume a phone proxy after the service's quick health check.
    pub fn pause_proxy(&mut self, name: &str, paused: bool) {
        if paused {
            self.paused_proxies.insert(name.to_owned());
        } else {
            self.paused_proxies.remove(name);
        }
    }

    /// Push the config's settings, speed caps and resolved proxies into the shared scheduler.
    pub fn configure(
        &mut self,
        config: &sr_config::Config,
        caps: &HashMap<String, f64>,
        proxies: &[sr_config::ProxyConfig],
    ) {
        set_upstreams(&self.upstreams, proxies.iter().map(Into::into));
        self.proxies = proxies
            .iter()
            .filter_map(|p| {
                Some(NicSpec {
                    name: p.name.clone(),
                    index: 0,
                    ip4: Some(p.addr?.ip()).filter(IpAddr::is_ipv4),
                    ip6: None,
                    weight: 1.0,
                    phone: true,
                    usable: true,
                })
            })
            .collect();
        let settings = config.settings();
        self.v6 = settings.v6;
        self.mode = config.mode;
        let app_caps: HashMap<String, f64> = config
            .apps
            .iter()
            .filter(|r| r.limit_mbit > 0.0)
            .map(|r| (r.id.clone(), r.limit_mbit))
            .collect();
        let mut sched = lock(&self.scheduler);
        sched.settings = settings;
        sched.limits.set_all(caps);
        sched.limits.set_apps(&app_caps);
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
            "mode = \"route\"\n[[proxies]]\nname = \"phone\"\naddr = \"192.168.42.129:1080\"\n",
        )
        .unwrap();
        e.configure(&cfg, &HashMap::new(), &cfg.proxies);
        let ls = [link("eno1", "1.1.1.1")];
        let r = e.step(&ls, &HashMap::new(), true, &|_, _| true);
        assert_eq!(r.plan.uplinks.len(), 1);
        let snap = e.scheduler.lock().unwrap().snapshot();
        let phone = snap.iter().find(|s| s.name == "phone").expect("phone slot");
        assert!(phone.phone);
    }

    #[test]
    fn a_link_with_share_zero_is_listed_but_never_used_by_the_proxy() {
        let (mut e, _) = engine();
        let ls = [link("eno1", "1.1.1.1"), link("wlan0", "2.2.2.2")];
        let w = HashMap::from([("wlan0".to_owned(), 0)]);
        let r = e.step(&ls, &w, true, &|_, _| true);
        assert_eq!(r.plan.switched_off, ["wlan0"]);
        let mut s = e.scheduler.lock().unwrap();
        let wlan = s
            .snapshot()
            .into_iter()
            .find(|x| x.name == "wlan0")
            .unwrap();
        assert!(wlan.present && !wlan.usable);
        for _ in 0..8 {
            let lease = s.acquire(Family::V4, &[], None).unwrap();
            assert_eq!(s.slot_name(lease.slot).as_deref(), Some("eno1"));
        }
    }

    fn uplink_names(r: &Round) -> Vec<&str> {
        r.plan.uplinks.iter().map(|u| u.name.as_str()).collect()
    }

    #[test]
    fn route_mode_adds_the_phone_adapter_next_to_the_direct_links() {
        let (mut e, clock) = engine();
        let cfg = sr_config::Config::parse(
            "mode = \"route\"\n[[proxies]]\nname = \"phone\"\naddr = \"192.168.42.129:1080\"\n",
        )
        .unwrap();
        e.configure(&cfg, &HashMap::new(), &cfg.proxies);
        let ls = [link("eno1", "1.1.1.1")];
        let without = e.step(&ls, &HashMap::new(), true, &|_, _| true);
        assert_eq!(uplink_names(&without), ["eno1"], "no adapter yet");

        e.srp0_ready = true;
        let both = e.step(&ls, &HashMap::new(), true, &|_, _| true);
        assert_eq!(uplink_names(&both), ["eno1", "srp0"]);
        assert!(
            both.commands
                .iter()
                .any(|c| c.join(" ").contains("nexthop dev srp0")),
            "{:?}",
            both.commands
        );

        // The phone stops answering: it leaves the route and the direct link stays.
        clock.advance(sr_core::scheduler::PROBE_EVERY_PHONE + 1.0);
        let phone_down = e.step(&ls, &HashMap::new(), true, &|n, _| n != "phone");
        assert_eq!(uplink_names(&phone_down), ["eno1"]);

        // Switched off: out as well, however healthy it is.
        let off = HashMap::from([("phone".to_owned(), 0)]);
        clock.advance(5.0);
        let switched_off = e.step(&ls, &off, true, &|_, _| true);
        assert_eq!(uplink_names(&switched_off), ["eno1"]);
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
        let up = std::sync::atomic::AtomicBool::new(false);
        let probe =
            |n: &str, _: Family| n != "wlan0" || up.load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            e.step(&ls, &HashMap::new(), true, &probe)
                .plan
                .uplinks
                .len(),
            1
        );
        up.store(true, std::sync::atomic::Ordering::Relaxed);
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
