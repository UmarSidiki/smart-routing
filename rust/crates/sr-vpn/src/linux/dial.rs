//! Connect to a destination over the link the scheduler picks.
//!
//! A slow link is not waited for: if the first attempt has not connected within `RACE_AFTER`, a
//! second link starts in parallel and the first to connect wins (the idea of RFC 8305, applied
//! across links). A failed attempt hands over to the next link at once. Every attempt releases
//! its own lease when it loses or fails, so a race never leaks a flow in the scheduler.

use std::collections::HashSet;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sr_core::family::Family;
use sr_core::scheduler::{Lease, SlotId};
use tokio::task::JoinSet;

use super::lock;
use crate::{AppChoice, Options};

/// How long one attempt may take before it counts as a timeout.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// When a second link starts racing the first.
const RACE_AFTER: Duration = Duration::from_millis(350);
/// A link that says "no route" is left alone a little longer than one that timed out.
const NO_PATH_COOLDOWN: f64 = 15.0;
const FAIL_COOLDOWN: f64 = 10.0;

/// Which connections a flow may use.
pub struct Choice<'a> {
    allowed: Option<HashSet<String>>,
    backup: Option<&'a str>,
    app_port: u16,
}

impl<'a> Choice<'a> {
    /// Route mode's phone adapter forces its proxy; otherwise an app rule narrows the choice.
    pub fn new(options: &Options, rule: Option<&'a AppChoice>, app_port: u16) -> Self {
        let allowed = match &options.forced_link {
            Some(link) => Some(HashSet::from([link.clone()])),
            None => rule
                .filter(|r| !r.allowed.is_empty())
                .map(|r| r.allowed.iter().cloned().collect()),
        };
        let backup = if options.forced_link.is_some() {
            None
        } else {
            rule.and_then(|r| r.backup.as_deref())
        };
        Self {
            allowed,
            backup,
            app_port,
        }
    }
}

enum Attempt {
    Won(Lease, String, TcpStream),
    /// Connected after another attempt won (or the race was given up); already cleaned up.
    Late,
    Failed {
        refused: bool,
    },
}

/// Connect to `remote`, or `None` when no allowed link can reach it.
pub async fn connect(
    options: &Arc<Options>,
    remote: SocketAddr,
    choice: &Choice<'_>,
) -> Option<(Lease, String, TcpStream)> {
    let family = Family::of(&remote.ip());
    let settled = Arc::new(AtomicBool::new(false));
    let mut tried: Vec<SlotId> = Vec::new();
    let mut set = JoinSet::new();
    if !launch(
        options, remote, family, choice, &mut tried, &settled, &mut set,
    ) {
        return None;
    }
    let race = tokio::time::sleep(RACE_AFTER);
    tokio::pin!(race);
    let mut raced = false;
    loop {
        tokio::select! {
            joined = set.join_next() => {
                match joined {
                    Some(Ok(Attempt::Won(lease, link, stream))) => return Some((lease, link, stream)),
                    Some(Ok(Attempt::Failed { refused: true })) => {
                        // The destination said no; another link would hear the same.
                        settled.store(true, Ordering::Release);
                        return None;
                    }
                    Some(_) => {
                        let more = launch(options, remote, family, choice, &mut tried, &settled, &mut set);
                        if !more && set.is_empty() {
                            settled.store(true, Ordering::Release);
                            return None;
                        }
                    }
                    None => {
                        settled.store(true, Ordering::Release);
                        return None;
                    }
                }
            }
            () = &mut race, if !raced => {
                raced = true;
                launch(options, remote, family, choice, &mut tried, &settled, &mut set);
            }
        }
    }
}

/// Start one more attempt on a link not tried yet. False when no link is left.
fn launch(
    options: &Arc<Options>,
    remote: SocketAddr,
    family: Family,
    choice: &Choice<'_>,
    tried: &mut Vec<SlotId>,
    settled: &Arc<AtomicBool>,
    set: &mut JoinSet<Attempt>,
) -> bool {
    let picked = {
        let mut sched = lock(&options.scheduler);
        let Some(lease) = sched.acquire_app(
            family,
            tried,
            Some(choice.app_port),
            choice.allowed.as_ref(),
            choice.backup,
        ) else {
            return false;
        };
        match sched.slot_name(lease.slot) {
            Some(link) => (lease, link),
            None => {
                sched.release(lease);
                return false;
            }
        }
    };
    let (lease, link) = picked;
    tried.push(lease.slot);
    let options = Arc::clone(options);
    let settled = Arc::clone(settled);
    set.spawn_blocking(move || attempt(&options, lease, link, remote, family, &settled));
    true
}

fn attempt(
    options: &Options,
    lease: Lease,
    link: String,
    remote: SocketAddr,
    family: Family,
    settled: &AtomicBool,
) -> Attempt {
    match options.dialer.dial(&link, remote, CONNECT_TIMEOUT) {
        Ok(stream) => {
            if settled.swap(true, Ordering::AcqRel) {
                lock(&options.scheduler).release(lease);
                Attempt::Late
            } else {
                Attempt::Won(lease, link, stream)
            }
        }
        Err(e) => {
            let mut sched = lock(&options.scheduler);
            sched.release(lease);
            if e.kind() == io::ErrorKind::ConnectionRefused {
                return Attempt::Failed { refused: true };
            }
            sched.report_failure(lease.slot, family, cooldown_after(&e));
            if matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::HostUnreachable
            ) {
                sched.report_timeout(lease.slot, family);
            }
            Attempt::Failed { refused: false }
        }
    }
}

fn cooldown_after(e: &io::Error) -> f64 {
    match e.kind() {
        io::ErrorKind::NetworkUnreachable
        | io::ErrorKind::NetworkDown
        | io::ErrorKind::AddrNotAvailable => NO_PATH_COOLDOWN,
        _ => FAIL_COOLDOWN,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::net::{Ipv4Addr, TcpListener};
    use std::sync::Mutex;
    use std::time::Instant;

    use sr_core::clock::SystemClock;
    use sr_core::scheduler::{NicSpec, Scheduler, Settings};
    use sr_proxy::dial::Dialer;

    use super::*;

    /// Links by name: how long a dial takes there, and whether it then fails.
    struct Slow(HashMap<&'static str, (Duration, bool)>);

    impl Dialer for Slow {
        fn resolve(&self, _: &str, _: u16) -> io::Result<Vec<SocketAddr>> {
            Err(io::Error::other("no dns"))
        }
        fn dial(&self, link: &str, addr: SocketAddr, _: Duration) -> io::Result<TcpStream> {
            let (delay, fails) = self.0[link];
            std::thread::sleep(delay);
            if fails {
                return Err(io::ErrorKind::TimedOut.into());
            }
            TcpStream::connect(addr)
        }
    }

    fn options(links: &[(&'static str, Duration, bool)]) -> Arc<Options> {
        let mut sched = Scheduler::new(
            Arc::new(SystemClock::new()),
            1,
            Settings {
                auto: false,
                ..Settings::default()
            },
        );
        let nics: Vec<NicSpec> = links
            .iter()
            .enumerate()
            .map(|(i, (name, _, _))| NicSpec {
                name: (*name).into(),
                index: i as u32,
                ip4: Some(Ipv4Addr::new(10, 0, i as u8, 2).into()),
                ip6: None,
                weight: 1.0,
                phone: false,
                usable: true,
            })
            .collect();
        sched.update(&nics);
        for (id, f) in sched.probes_due() {
            sched.report_probe(id, f, true);
        }
        Arc::new(Options {
            adapter: "test0".into(),
            address4: Ipv4Addr::LOCALHOST,
            address6: std::net::Ipv6Addr::LOCALHOST,
            add_routes: false,
            forced_link: None,
            scheduler: Arc::new(Mutex::new(sched)),
            dialer: Arc::new(Slow(links.iter().map(|(n, d, f)| (*n, (*d, *f))).collect())),
            index_of: Arc::new(|_| None),
            apps: Arc::default(),
            identify: Arc::new(|_, _, _| None),
            log: Arc::new(|_| {}),
        })
    }

    fn server() -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || for _ in l.incoming() {});
        addr
    }

    fn active(o: &Options) -> u32 {
        lock(&o.scheduler).snapshot().iter().map(|s| s.active).sum()
    }

    #[tokio::test]
    async fn a_slow_link_is_raced_and_the_fast_one_wins() {
        let o = options(&[
            ("slow", Duration::from_secs(3), false),
            ("fast", Duration::from_millis(10), false),
        ]);
        let target = server();
        let started = Instant::now();
        for _ in 0..2 {
            let choice = Choice::new(&o, None, 40_000);
            let (lease, link, _s) = connect(&o, target, &choice).await.unwrap();
            assert_eq!(link, "fast");
            lock(&o.scheduler).release(lease);
        }
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "never waited for the slow link"
        );
        // The slow attempts finish later and give their leases back.
        std::thread::sleep(Duration::from_millis(3200));
        assert_eq!(active(&o), 0);
    }

    #[tokio::test]
    async fn a_failing_link_hands_over_at_once() {
        let o = options(&[
            ("dead", Duration::from_millis(5), true),
            ("good", Duration::from_millis(5), false),
        ]);
        let target = server();
        for _ in 0..3 {
            let choice = Choice::new(&o, None, 40_001);
            let (lease, link, _s) = connect(&o, target, &choice).await.unwrap();
            assert_eq!(link, "good");
            lock(&o.scheduler).release(lease);
        }
        assert_eq!(active(&o), 0);
    }

    #[tokio::test]
    async fn a_refused_destination_ends_the_race() {
        let o = options(&[
            ("a", Duration::from_millis(1), false),
            ("b", Duration::from_millis(1), false),
        ]);
        let closed = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let choice = Choice::new(&o, None, 40_002);
        assert!(connect(&o, closed, &choice).await.is_none());
        let failed: u64 = lock(&o.scheduler).snapshot().iter().map(|s| s.failed).sum();
        assert_eq!(failed, 0, "no link is blamed for the site's answer");
        assert_eq!(active(&o), 0);
    }
}
