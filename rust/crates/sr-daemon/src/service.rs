//! The long-running loop: wake on network events or a timer, run one engine round, apply if changed.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use sr_config::{Config, SharingMode};
use sr_core::allowance::{self, period_key, Usage};
use sr_core::clock::SystemClock;
use sr_linux::identity::{self, Identity};
use sr_linux::model::Interface;
use sr_linux::weights;

use crate::engine::{Engine, Round};
use crate::probe;

// The service loop itself runs on Linux only.
#[cfg(target_os = "linux")]
use {
    crate::{events, snapshot, usage},
    std::io::{BufRead, BufReader},
    std::process::{Command, Stdio},
    std::sync::mpsc::{self, RecvTimeoutError},
    std::thread,
    std::time::{Duration, Instant},
};

pub const WEIGHTS_FILE: &str = "/etc/smart-multipath.weights";
pub const DISABLED_FLAG: &str = "/etc/smart-routing/disabled";
#[cfg(target_os = "linux")]
const TICK: Duration = Duration::from_secs(5);
#[cfg(target_os = "linux")]
const DEBOUNCE: Duration = Duration::from_millis(400);
#[cfg(target_os = "linux")]
const OWN_METRIC: u32 = 10;

pub use sr_platform::is_root;

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The service owns the system file; a normal user reads their own.
pub fn config_path() -> PathBuf {
    if is_root() {
        PathBuf::from(sr_config::SYSTEM_PATH)
    } else {
        sr_config::default_path()
    }
}

/// The config file, or defaults if it is missing or broken (a typo must not stop routing).
pub fn load_config(log: &dyn Fn(&str)) -> Config {
    Config::load(&config_path()).unwrap_or_else(|e| {
        log(&format!("{e}; using defaults"));
        Config::default()
    })
}

/// The older weights file (`/etc/smart-multipath.weights`), overridden per link by the config's shares.
pub fn load_weights(config: &Config) -> HashMap<String, u32> {
    let mut shares = fs::read_to_string(WEIGHTS_FILE)
        .map(|t| weights::parse(&t))
        .unwrap_or_default();
    shares.extend(config.shares());
    shares
}

/// Shares per adapter, looked up by the network it is on before its adapter name. An adapter
/// kept for a phone proxy carries only traffic to the proxy, so its share is 0.
pub fn weights_for(
    config: &Config,
    links: &[Interface],
    identity: &Identity,
    excluded: &HashSet<String>,
) -> HashMap<String, u32> {
    let mut shares = fs::read_to_string(WEIGHTS_FILE)
        .map(|t| weights::parse(&t))
        .unwrap_or_default();
    for link in links {
        let key = identity.key(&link.name);
        shares.insert(
            link.name.clone(),
            if excluded.contains(&link.name) {
                0
            } else {
                config.share_for(key.as_deref(), &link.name)
            },
        );
    }
    for proxy in &config.proxies {
        shares.insert(proxy.name.clone(), config.share_for(None, &proxy.name));
    }
    shares
}

/// Give each configured proxy an address for this round: a fixed one, or the gateway of a
/// network the person trusts. The adapter that hosts a phone proxy is kept for it alone.
pub fn resolve_proxies(
    config: &Config,
    links: &[Interface],
    identity: &Identity,
    pinned: &sr_platform::Pinned,
) -> (Vec<sr_config::ProxyConfig>, HashSet<String>, Vec<String>) {
    let mut resolved = Vec::new();
    let mut excluded = HashSet::new();
    let mut notes = Vec::new();
    for proxy in &config.proxies {
        let adapter = links.iter().find(|i| {
            i.candidate
                && i.is_up()
                && proxy
                    .networks
                    .iter()
                    .any(|n| identity.key(&i.name).as_deref() == Some(n.as_str()) || i.name == *n)
        });
        if let (Some(link), false) = (adapter, proxy.networks.is_empty()) {
            // A trusted proxy network carries only traffic to the proxy, also while the proxy
            // app is not answering: otherwise the tether would flip into sharing and back.
            // (The window says "Kept for …" on that connection; it is not a warning.)
            excluded.insert(link.name.clone());
        }
        let addr = match proxy.addr {
            Some(addr) => Some(addr),
            None => {
                let Some(link) = adapter else {
                    notes.push(format!(
                        "{}: join one of its networks to use this phone proxy.",
                        proxy.name
                    ));
                    continue;
                };
                let Some(gateway) = link.gateway.as_deref().and_then(|g| g.parse().ok()) else {
                    notes.push(format!(
                        "{}: its network has no address yet. Reconnect the phone's tethering.",
                        proxy.name
                    ));
                    continue;
                };
                let addr = std::net::SocketAddr::new(gateway, proxy.port);
                if pinned
                    .dial(&link.name, addr, std::time::Duration::from_secs(2))
                    .is_err()
                {
                    let network = identity
                        .key(&link.name)
                        .unwrap_or_else(|| link.name.clone());
                    notes.push(format!(
                        "You joined {network}, but {} did not answer at {addr}. Check that the proxy is running.",
                        proxy.name
                    ));
                    continue;
                }
                Some(addr)
            }
        };
        let mut one = proxy.clone();
        one.addr = addr;
        one.via = adapter.map(|link| link.name.clone());
        resolved.push(one);
    }
    (resolved, excluded, notes)
}

/// Upstream proxies in the form the proxy and health probes use.
pub fn upstreams_of(proxies: &[sr_config::ProxyConfig]) -> Vec<sr_proxy::upstream::Upstream> {
    proxies.iter().map(Into::into).collect()
}

/// Caps per adapter, also looked up by network first.
pub fn caps_for(config: &Config, links: &[Interface], identity: &Identity) -> HashMap<String, f64> {
    let mut caps = HashMap::new();
    let mut add = |name: &str, key: Option<&str>| {
        let cap = config.cap_for(key, name);
        if cap > 0.0 {
            caps.insert(name.to_owned(), cap);
        }
    };
    for link in links {
        add(&link.name, identity.key(&link.name).as_deref());
    }
    for proxy in &config.proxies {
        add(&proxy.name, None);
    }
    caps
}

fn blocked_links(
    config: &Config,
    links: &[Interface],
    identity: &Identity,
    usage: &mut Usage,
    now: i64,
) -> HashSet<String> {
    let mut blocked = HashSet::new();
    let mut check = |name: &str, key: Option<&str>| {
        let Some(settings) = config.link_for(key, name) else {
            return;
        };
        if settings.allowance_gb <= 0.0 {
            return;
        }
        let period = period_key(now, settings.period);
        let store = key.map_or_else(|| name.to_owned(), str::to_owned);
        if allowance::level(usage.used(&store, &period), settings.allowance_gb)
            == allowance::Level::Used
        {
            blocked.insert(name.to_owned());
        }
    };
    for link in links {
        check(&link.name, identity.key(&link.name).as_deref());
    }
    for proxy in &config.proxies {
        check(&proxy.name, None);
    }
    blocked
}

/// Run one round against the real host. `apply_now` installs the routes (needs root).
pub fn run_once(
    engine: &mut Engine,
    apply_now: bool,
    usage: Option<&mut Usage>,
) -> Result<Round, String> {
    let config = load_config(&|m| eprintln!("smart-routing: {m}"));
    let identity = identity::snapshot();
    let pinned = Arc::clone(&engine.pinned);
    let links = pinned.platform().interfaces()?;
    let (proxies, excluded, notes) = resolve_proxies(&config, &links, &identity, &pinned);
    let caps = caps_for(&config, &links, &identity);
    engine.configure(&config, &caps, &proxies);
    engine.blocked = usage.map_or_else(HashSet::new, |u| {
        blocked_links(&config, &links, &identity, u, unix_now())
    });
    let shares = weights_for(&config, &links, &identity, &excluded);
    let upstreams = upstreams_of(&proxies);
    let mut round = engine.step(&links, &shares, true, &|link, family| match upstreams
        .iter()
        .find(|u| u.name == link)
    {
        Some(up) => sr_proxy::upstream::probe_via(up, probe::PROBE_TIMEOUT, &pinned),
        None => probe::link_has_internet(&pinned, link, family),
    });
    round.identity = identity;
    round.proxies = proxies;
    round.plan.warnings.extend(notes);
    if apply_now && round.changed {
        if Path::new(DISABLED_FLAG).exists() {
            return Ok(round);
        }
        if config.mode == SharingMode::Off {
            let _ = sr_linux::sysctl::restore(
                Path::new(sr_linux::sysctl::SYSTEM_ROOT),
                Path::new(sr_linux::sysctl::BACKUP),
            );
        } else {
            let mut names: Vec<String> =
                round.plan.uplinks.iter().map(|u| u.name.clone()).collect();
            names.extend(round.proxies.iter().filter_map(|p| p.via.clone()));
            if let Err(e) = sr_linux::sysctl::apply(
                Path::new(sr_linux::sysctl::SYSTEM_ROOT),
                Path::new(sr_linux::sysctl::BACKUP),
                &names,
            ) {
                engine.invalidate();
                return Err(format!("kernel settings: {e}"));
            }
        }
        if let Err(e) = pinned.platform().apply(&round.plan) {
            engine.invalidate();
            return Err(e);
        }
    }
    Ok(round)
}

/// Why the service loop woke before its timer.
#[derive(Debug)]
pub enum Wake {
    /// Routes, links or addresses changed; they come in bursts.
    Network,
    /// A setting was saved through the control socket; act on it at once.
    Settings,
}

#[cfg(target_os = "linux")]
fn spawn_monitor(tx: mpsc::Sender<Wake>) -> std::io::Result<()> {
    let mut child = Command::new("ip")
        .args(events::MONITOR_ARGS)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let out = child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("no stdout"))?;
    thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if events::parse_line(&line, OWN_METRIC).is_some() && tx.send(Wake::Network).is_err() {
                break;
            }
        }
        let _ = child.wait();
    });
    Ok(())
}

/// Never returns unless the event stream ends.
pub fn run_forever(log: &dyn Fn(&str)) -> Result<(), String> {
    let mut engine = Engine::new(Arc::new(SystemClock::new()), 0x5eed);
    if !engine.pinned.platform().can_route() {
        return Err("this OS cannot balance with routes; run `sr proxy` instead".into());
    }
    if !is_root() {
        return Err("the daemon changes routes and must run as root".into());
    }
    #[cfg(target_os = "linux")]
    {
        run_forever_linux(&mut engine, log)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (&mut engine, log);
        Err("the background service runs on Linux only".into())
    }
}

#[cfg(target_os = "linux")]
fn start_vpn(engine: &Engine) -> Result<sr_vpn::Handle, String> {
    use sr_proxy::dial::PlatformDialer;

    let pinned = Arc::clone(&engine.pinned);
    let dialer = Arc::new(PlatformDialer::new(
        Arc::clone(&pinned),
        Arc::clone(&engine.upstreams),
    ));
    let index_pinned = Arc::clone(&pinned);
    let index_of = Arc::new(move |name: &str| index_pinned.platform().interface_index(name));
    sr_vpn::start(sr_vpn::Options {
        adapter: sr_vpn::ADAPTER.into(),
        address4: sr_vpn::ADDRESS4.parse().expect("literal"),
        address6: sr_vpn::ADDRESS6.parse().expect("literal"),
        add_routes: true,
        forced_link: None,
        scheduler: Arc::clone(&engine.scheduler),
        dialer,
        index_of,
        apps: Arc::clone(&engine.app_rules),
        identify: Arc::new(|udp, port, remote| {
            let proto = if udp {
                sr_apps::Proto::Udp
            } else {
                sr_apps::Proto::Tcp
            };
            sr_apps::lookup(proto, port, remote).map(|a| sr_vpn::Seen {
                id: a.id,
                name: a.name,
                exe: a.exe,
            })
        }),
        log: Arc::new(|m: &str| eprintln!("smart-routing: {m}")),
    })
}

/// Route mode's small adapter for a phone proxy: everything the kernel sends to it is relayed
/// through that proxy, and UDP is left to the direct links.
#[cfg(target_os = "linux")]
fn start_phone_tunnel(engine: &Engine, proxy: &str) -> Result<sr_vpn::Handle, String> {
    use sr_proxy::dial::PlatformDialer;

    let pinned = Arc::clone(&engine.pinned);
    let dialer = Arc::new(PlatformDialer::new(
        Arc::clone(&pinned),
        Arc::clone(&engine.upstreams),
    ));
    let index_pinned = Arc::clone(&pinned);
    let index_of = Arc::new(move |name: &str| index_pinned.platform().interface_index(name));
    sr_vpn::start(sr_vpn::Options {
        adapter: sr_vpn::PHONE_ADAPTER.into(),
        address4: sr_vpn::PHONE_ADDRESS4.parse().expect("literal"),
        address6: sr_vpn::PHONE_ADDRESS6.parse().expect("literal"),
        add_routes: false,
        forced_link: Some(proxy.to_owned()),
        scheduler: Arc::clone(&engine.scheduler),
        dialer,
        index_of,
        apps: sr_vpn::AppRules::default(),
        identify: Arc::new(|_, _, _| None),
        log: Arc::new(|m: &str| eprintln!("smart-routing: {m}")),
    })
}

#[cfg(target_os = "linux")]
fn wait_for_adapter(engine: &Engine, name: &str) -> bool {
    for _ in 0..40 {
        if engine.pinned.platform().interface_index(name).is_some() {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    false
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct ProxyWatch {
    fails: u8,
    oks: u8,
    paused: bool,
}

#[cfg(target_os = "linux")]
fn check_proxies(
    engine: &mut Engine,
    proxies: &[sr_config::ProxyConfig],
    watch: &mut HashMap<String, ProxyWatch>,
    log: &dyn Fn(&str),
) {
    let mut seen = HashSet::new();
    for proxy in proxies {
        let (Some(addr), Some(via)) = (proxy.addr, proxy.via.as_deref()) else {
            continue;
        };
        seen.insert(proxy.name.clone());
        let ok = engine
            .pinned
            .dial(via, addr, std::time::Duration::from_secs(2))
            .is_ok();
        let state = watch.entry(proxy.name.clone()).or_default();
        if ok {
            state.oks = state.oks.saturating_add(1);
            state.fails = 0;
            if state.paused && state.oks >= 2 {
                state.paused = false;
                engine.pause_proxy(&proxy.name, false);
                log(&format!("{} proxy is answering again", proxy.name));
            }
        } else {
            state.fails = state.fails.saturating_add(1);
            state.oks = 0;
            if !state.paused && state.fails >= 3 {
                state.paused = true;
                engine.pause_proxy(&proxy.name, true);
                log(&format!(
                    "{} proxy is not answering; it is resting and will be retried",
                    proxy.name
                ));
            }
        }
    }
    watch.retain(|name, _| seen.contains(name));
}

#[cfg(target_os = "linux")]
fn run_forever_linux(engine: &mut Engine, log: &dyn Fn(&str)) -> Result<(), String> {
    use crate::control::Control;
    use sr_api::Snapshot;

    let mut usage = usage::load(Path::new(usage::PATH));
    let (wake, rx) = mpsc::channel();
    let control = Arc::new(Control::new(engine, wake.clone()));
    control
        .serve()
        .map_err(|e| format!("cannot open the control socket: {e}"))?;
    if let Err(e) = snapshot::write_version(Path::new("/")) {
        log(&format!("cannot write the version file: {e}"));
    }
    let config = load_config(log);
    if config.proxy_autostart {
        if let Err(e) = control.start_proxy(&config.proxy_listen) {
            log(&format!("local proxy not started: {e}"));
        }
    }
    spawn_monitor(wake).map_err(|e| format!("cannot start `ip monitor`: {e}"))?;
    let mut last_bytes: HashMap<String, u64> = HashMap::new();
    let mut warned: HashSet<String> = HashSet::new();
    let mut last_save = Instant::now();
    let mut last_proxy_check = Instant::now() - Duration::from_secs(60);
    let mut proxy_watch: HashMap<String, ProxyWatch> = HashMap::new();
    let mut vpn: Option<sr_vpn::Handle> = None;
    let mut phone_tunnel: Option<sr_vpn::Handle> = None;
    let mut phone_tunnel_for: Option<String> = None;
    loop {
        let config = load_config(log);
        let wanted = config.mode;
        let first_proxy = config.proxies.first().map(|p| p.name.clone());
        if wanted != SharingMode::Route {
            if let Some(mut handle) = phone_tunnel.take() {
                handle.stop();
                phone_tunnel_for = None;
                engine.srp0_ready = false;
                log("Phone proxy adapter off");
            }
        }
        match (wanted, vpn.is_some()) {
            (SharingMode::Vpn, false) => match start_vpn(engine) {
                Ok(handle) => {
                    vpn = Some(handle);
                }
                Err(e) => log(&format!("VPN mode could not start: {e}")),
            },
            (SharingMode::Vpn, true) => {}
            (_, true) => {
                if let Some(mut handle) = vpn.take() {
                    handle.stop();
                    log("VPN mode off");
                }
            }
            (_, false) => {}
        }
        // Say the new mode at once; the rest of the snapshot follows when this round ends.
        if let Some(snap) = control
            .snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            snap.mode = wanted;
        }
        if wanted == SharingMode::Route {
            match &first_proxy {
                Some(proxy) if phone_tunnel_for.as_deref() != Some(proxy.as_str()) => {
                    if let Some(mut handle) = phone_tunnel.take() {
                        handle.stop();
                    }
                    match start_phone_tunnel(engine, proxy) {
                        Ok(handle) => {
                            engine.srp0_ready = wait_for_adapter(engine, sr_vpn::PHONE_ADAPTER);
                            phone_tunnel = Some(handle);
                            phone_tunnel_for = Some(proxy.clone());
                            log(&format!(
                                "phone proxy adapter {} for {proxy}",
                                sr_vpn::PHONE_ADAPTER
                            ));
                        }
                        Err(e) => {
                            engine.srp0_ready = false;
                            phone_tunnel_for = None;
                            log(&format!("phone proxy adapter could not start: {e}"));
                        }
                    }
                }
                None => {
                    if let Some(mut handle) = phone_tunnel.take() {
                        handle.stop();
                        phone_tunnel_for = None;
                        engine.srp0_ready = false;
                        log("Phone proxy adapter off");
                    }
                }
                _ => {}
            }
        }
        match run_once(engine, true, Some(&mut usage)) {
            Ok(round) => {
                // VPN mode reads these for every new flow; resolving them here keeps that cheap.
                *engine.app_rules.write().unwrap_or_else(|e| e.into_inner()) = crate::apps::resolve(
                    &config.apps,
                    &round.identity,
                    &round.interfaces,
                    &round.proxies,
                );
                if round.changed {
                    log(&format!(
                        "applied: ip {}",
                        round
                            .commands
                            .iter()
                            .map(|c| c.join(" "))
                            .collect::<Vec<_>>()
                            .join("; ip ")
                    ));
                }
                let config = load_config(log);
                if last_proxy_check.elapsed() >= Duration::from_secs(15) {
                    check_proxies(engine, &round.proxies, &mut proxy_watch, log);
                    last_proxy_check = Instant::now();
                }
                let stats = engine
                    .scheduler
                    .lock()
                    .map(|s| s.snapshot())
                    .unwrap_or_default();
                let now = unix_now();
                for s in stats.iter().filter(|s| s.present) {
                    let key = round
                        .identity
                        .key(&s.name)
                        .unwrap_or_else(|| s.name.clone());
                    let period = config
                        .link_for(round.identity.key(&s.name).as_deref(), &s.name)
                        .map_or(sr_core::allowance::Period::Month, |l| l.period);
                    let total = s.bytes_in + s.bytes_out;
                    let delta =
                        total.saturating_sub(last_bytes.insert(s.name.clone(), total).unwrap_or(0));
                    usage.add(&key, &period_key(now, period), delta);
                    if let Some(settings) =
                        config.link_for(round.identity.key(&s.name).as_deref(), &s.name)
                    {
                        let used = usage.used(&key, &period_key(now, settings.period));
                        if allowance::level(used, settings.allowance_gb) == allowance::Level::Near
                            && warned.insert(key.clone())
                        {
                            log(&format!(
                                "{} has used {:.0}% of its data allowance",
                                key,
                                allowance::fraction(used, settings.allowance_gb) * 100.0
                            ));
                        }
                    }
                }
                if last_save.elapsed() >= Duration::from_secs(10) {
                    if let Err(e) = usage::save(Path::new(usage::PATH), &usage) {
                        log(&format!("cannot save data usage: {e}"));
                    }
                    last_save = Instant::now();
                }
                let mut snap = snapshot::build(
                    &round,
                    &stats,
                    &config,
                    &mut usage,
                    control.proxy_listen(),
                    true,
                    None,
                );
                if config.mode == SharingMode::Vpn {
                    let working = stats
                        .iter()
                        .filter(|s| {
                            s.present
                                && s.usable
                                && s.state[0] != sr_core::scheduler::LinkState::Down
                        })
                        .count();
                    snap.online = vpn.is_some() && working >= 2;
                }
                *control.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = Some(snap);
            }
            Err(e) => {
                log(&format!("apply failed: {e}"));
                let stats = engine
                    .scheduler
                    .lock()
                    .map(|s| s.snapshot())
                    .unwrap_or_default();
                let snap = Snapshot {
                    service: true,
                    stats: stats.iter().map(sr_api::LinkSnapshot::from).collect(),
                    proxy_listen: control.proxy_listen(),
                    error: Some(e),
                    ..Snapshot::default()
                };
                *control.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = Some(snap);
            }
        }
        engine.tick(TICK.as_secs_f64());
        match rx.recv_timeout(TICK) {
            Ok(Wake::Settings) => while rx.try_recv().is_ok() {},
            Ok(Wake::Network) => {
                // Network events come in bursts; let them settle, then drain.
                thread::sleep(DEBOUNCE);
                while rx.try_recv().is_ok() {}
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                let _ = usage::save(Path::new(usage::PATH), &usage);
                return Err("`ip monitor` ended".into());
            }
        }
    }
}
