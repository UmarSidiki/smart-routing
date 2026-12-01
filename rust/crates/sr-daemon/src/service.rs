//! The long-running loop: wake on network events or a timer, run one engine round, apply if changed.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;
use std::{fs, thread};

use sr_config::Config;
use sr_core::clock::SystemClock;
use sr_linux::weights;

use crate::engine::{Engine, Round};
use crate::events::{self, Event};
use crate::probe;

pub const WEIGHTS_FILE: &str = "/etc/smart-multipath.weights";
pub const DISABLED_FLAG: &str = "/etc/smart-routing/disabled";
const TICK: Duration = Duration::from_secs(5);
const DEBOUNCE: Duration = Duration::from_millis(400);
const OWN_METRIC: u32 = 10;

pub use sr_platform::is_root;

/// The config file, or defaults if it is missing or broken (a typo must not stop routing).
pub fn load_config(log: &dyn Fn(&str)) -> Config {
    Config::load(&sr_config::default_path()).unwrap_or_else(|e| {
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

/// The config's upstream proxies in the form the proxy and the health probes use.
pub fn upstreams(config: &Config) -> Vec<sr_proxy::upstream::Upstream> {
    config.proxies.iter().map(Into::into).collect()
}

/// Run one round against the real host. `apply_now` installs the routes (needs root).
pub fn run_once(engine: &mut Engine, apply_now: bool) -> Result<Round, String> {
    let config = load_config(&|m| eprintln!("smart-routing: {m}"));
    engine.configure(&config);
    let upstreams = upstreams(&config);
    let pinned = Arc::clone(&engine.pinned);
    let links = pinned.platform().interfaces()?;
    let round = engine.step(
        &links,
        &load_weights(&config),
        true,
        &|link, family| match upstreams.iter().find(|u| u.name == link) {
            Some(up) => sr_proxy::upstream::probe(up, probe::PROBE_TIMEOUT),
            None => probe::link_has_internet(&pinned, link, family),
        },
    );
    if apply_now && round.changed {
        if Path::new(DISABLED_FLAG).exists() {
            return Ok(round);
        }
        let links: Vec<String> = round.plan.uplinks.iter().map(|u| u.name.clone()).collect();
        if let Err(e) = sr_linux::sysctl::apply(Path::new("/"), &links) {
            engine.invalidate();
            return Err(format!("kernel settings: {e}"));
        }
        if let Err(e) = pinned.platform().apply(&round.plan) {
            engine.invalidate();
            return Err(e);
        }
    }
    Ok(round)
}

fn spawn_monitor() -> std::io::Result<Receiver<Event>> {
    let mut child = Command::new("ip")
        .args(events::MONITOR_ARGS)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let out = child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("no stdout"))?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(ev) = events::parse_line(&line, OWN_METRIC) {
                if tx.send(ev).is_err() {
                    break;
                }
            }
        }
        let _ = child.wait();
    });
    Ok(rx)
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
    let rx = spawn_monitor().map_err(|e| format!("cannot start `ip monitor`: {e}"))?;
    loop {
        match run_once(&mut engine, true) {
            Ok(r) if r.changed => log(&format!(
                "applied: ip {}",
                r.commands
                    .iter()
                    .map(|c| c.join(" "))
                    .collect::<Vec<_>>()
                    .join("; ip ")
            )),
            Ok(_) => {}
            Err(e) => log(&format!("apply failed: {e}")),
        }
        engine.tick(TICK.as_secs_f64());
        match rx.recv_timeout(TICK) {
            Ok(_) => {
                // Events come in bursts; let it settle, then drain.
                thread::sleep(DEBOUNCE);
                while rx.try_recv().is_ok() {}
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("`ip monitor` ended".into()),
        }
    }
}
