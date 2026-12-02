//! VPN mode on Linux: the adapter, its routes, and the loop that hands every new flow to the
//! TCP or UDP relay.

mod dial;
mod icmp;
mod tcp;
mod tun_io;
mod udp;

use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ipstack::{IpStack, IpStackConfig, IpStackStream};
use sr_core::limits::Direction;
use sr_core::scheduler::{Lease, Scheduler};
use tun_rs::DeviceBuilder;

use crate::{AppChoice, Options};

pub struct Handle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Handle {
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop();
    }
}

fn lock(s: &Mutex<Scheduler>) -> MutexGuard<'_, Scheduler> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

fn run_ip(args: &[String]) -> Result<(), String> {
    let out = Command::new("ip")
        .args(args)
        .output()
        .map_err(|e| format!("ip: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "ip {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// The `/1` routes, and IPv6 either through the adapter or blocked, so apps fall back to IPv4 at
/// once instead of leaving through one link.
fn routes_on(adapter: &str, with_ipv6: bool) -> Result<(), String> {
    if with_ipv6 {
        // The blocks from an earlier "no IPv6" round would still win over the adapter's routes.
        unblock_ipv6();
    }
    for args in crate::route_commands_for(adapter, with_ipv6) {
        run_ip(&args)?;
    }
    if !with_ipv6 {
        for net in ["::/1", "8000::/1"] {
            let _ = run_ip(&["-6".into(), "route".into(), "del".into(), net.into()]);
            run_ip(&[
                "-6".into(),
                "route".into(),
                "replace".into(),
                "unreachable".into(),
                net.into(),
                "metric".into(),
                "10".into(),
            ])?;
        }
    }
    Ok(())
}

fn routes_off(adapter: &str) {
    for args in crate::cleanup_commands_for(adapter) {
        if !args.iter().any(|a| a == "link") {
            let _ = run_ip(&args);
        }
    }
    unblock_ipv6();
}

fn unblock_ipv6() {
    for net in ["::/1", "8000::/1"] {
        let _ = run_ip(&[
            "-6".into(),
            "route".into(),
            "del".into(),
            "unreachable".into(),
            net.into(),
            "metric".into(),
            "10".into(),
        ]);
    }
}

pub fn start(options: Options) -> Result<Handle, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let options = Arc::new(options);
    let thread = std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                (options.log)(&format!("VPN mode could not start: {e}"));
                return;
            }
        };
        if let Err(e) = runtime.block_on(run(Arc::clone(&options), flag)) {
            (options.log)(&format!("{} stopped: {e}", options.adapter));
        }
    });
    Ok(Handle {
        stop,
        thread: Some(thread),
    })
}

fn present_links(options: &Options) -> Vec<String> {
    lock(&options.scheduler)
        .snapshot()
        .into_iter()
        .filter(|s| s.present)
        .map(|s| s.name)
        .collect()
}

/// Loose reverse-path filtering on the links in use: once the `/1` routes point at the adapter,
/// strict filtering would drop the replies to pinned sockets.
fn kernel_settings(links: &[String]) {
    let _ = sr_linux::sysctl::apply(
        Path::new(sr_linux::sysctl::SYSTEM_ROOT),
        Path::new(sr_linux::sysctl::BACKUP),
        links,
    );
}

async fn run(options: Arc<Options>, stop: Arc<AtomicBool>) -> Result<(), String> {
    let adapter = options.adapter.clone();
    let _ = run_ip(&["link".into(), "del".into(), adapter.clone()]);
    let device = Arc::new(
        DeviceBuilder::new()
            .name(adapter.clone())
            .ipv4(options.address4, 24, None)
            .ipv6(options.address6, 64)
            .mtu(crate::MTU)
            .offload(false)
            .enable(true)
            .build_async()
            .map_err(|e| format!("cannot create {adapter}: {e}"))?,
    );
    let mut config = IpStackConfig::default();
    config
        .mtu(crate::MTU)
        .map_err(|e| format!("bad MTU: {e}"))?;
    let mut stack = IpStack::new(config, tun_io::TunIo(device));

    if options.add_routes {
        kernel_settings(&present_links(&options));
        let v6 = lock(&options.scheduler).v6_allowed();
        if let Err(e) = routes_on(&adapter, v6) {
            routes_off(&adapter);
            return Err(format!("routes not set: {e}"));
        }
        (options.log)("VPN mode on: every app now uses the best connection");
    } else {
        (options.log)(&format!("{adapter} is ready for the phone proxy"));
    }
    let monitor = options.add_routes.then(|| {
        let options = Arc::clone(&options);
        let stop = Arc::clone(&stop);
        tokio::spawn(async move { monitor(options, stop).await })
    });

    while !stop.load(Ordering::Relaxed) {
        let accepted = tokio::select! {
            a = stack.accept() => a,
            () = tokio::time::sleep(Duration::from_millis(250)) => continue,
        };
        match accepted {
            Ok(IpStackStream::Tcp(tcp)) => {
                tokio::spawn(tcp::flow(tcp, Arc::clone(&options)));
            }
            Ok(IpStackStream::Udp(udp)) => {
                tokio::spawn(udp::flow(udp, Arc::clone(&options)));
            }
            Ok(IpStackStream::UnknownTransport(unknown)) => {
                icmp::relay(unknown, Arc::clone(&options));
            }
            Ok(IpStackStream::UnknownNetwork(_)) => {}
            Err(_) => break,
        }
    }
    if let Some(monitor) = monitor {
        monitor.abort();
    }
    if options.add_routes {
        routes_off(&adapter);
        let _ = sr_linux::sysctl::restore(
            Path::new(sr_linux::sysctl::SYSTEM_ROOT),
            Path::new(sr_linux::sysctl::BACKUP),
        );
        (options.log)("VPN mode off");
    }
    let _ = run_ip(&["link".into(), "del".into(), adapter]);
    Ok(())
}

/// Keep the routes in step with IPv6 and with how many connections work. With fewer than two
/// working connections the routes step aside (the adapter stays): after 10 s, or 2 min while a
/// transfer is running, and they come back 3 s after a second connection works. It switches at
/// most once per 30 s, because each switch cuts the connections that are open.
async fn monitor(options: Arc<Options>, stop: Arc<AtomicBool>) {
    let mut paused = false;
    let mut below_since: Option<Instant> = None;
    let mut above_since: Option<Instant> = None;
    let mut last_switch = Instant::now() - Duration::from_secs(60);
    let mut v6 = lock(&options.scheduler).v6_allowed();
    let mut links = present_links(&options);
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let now_links = present_links(&options);
        if now_links != links {
            kernel_settings(&now_links);
            links = now_links;
        }
        let now = Instant::now();
        let (live, moving, allowed) = {
            let s = lock(&options.scheduler);
            let snap = s.snapshot();
            let live = snap
                .iter()
                .filter(|s| {
                    s.present && s.usable && s.state[0] != sr_core::scheduler::LinkState::Down
                })
                .count();
            let moving = snap.iter().map(|s| s.rate_in + s.rate_out).sum::<f64>() > 50_000.0;
            (live, moving, s.v6_allowed())
        };
        if allowed != v6 {
            v6 = allowed;
            if !paused {
                let _ = routes_on(&options.adapter, v6);
            }
        }
        if live < 2 {
            above_since = None;
            let since = *below_since.get_or_insert(now);
            let wait = if moving { 120 } else { 10 };
            if !paused
                && now.duration_since(since) >= Duration::from_secs(wait)
                && now.duration_since(last_switch) >= Duration::from_secs(30)
            {
                routes_off(&options.adapter);
                paused = true;
                last_switch = now;
                (options.log)(
                    "VPN mode paused: one connection left. It resumes when a second one works.",
                );
            }
        } else {
            below_since = None;
            let since = *above_since.get_or_insert(now);
            if paused
                && now.duration_since(since) >= Duration::from_secs(3)
                && now.duration_since(last_switch) >= Duration::from_secs(30)
            {
                let _ = routes_on(&options.adapter, v6);
                paused = false;
                last_switch = now;
                (options.log)("VPN mode resumed");
            }
        }
    }
}

/// The rule for the app behind a flow. Free when no rule exists (nothing is looked up);
/// otherwise the app is found in `/proc`, off the async threads.
async fn rule_for(
    options: &Arc<Options>,
    udp: bool,
    port: u16,
    remote: SocketAddr,
) -> Option<AppChoice> {
    if options.forced_link.is_some() {
        return None;
    }
    let empty = options.apps.read().map_or(true, |rules| rules.is_empty());
    if empty {
        return None;
    }
    let identify = Arc::clone(&options.identify);
    let seen = tokio::task::spawn_blocking(move || identify(udp, port, remote))
        .await
        .ok()??;
    let rules = options.apps.read().ok()?;
    crate::choose(&rules, &seen)
}

/// Wait as long as the link's (and the app's) speed cap asks before moving `bytes`.
async fn pace(
    scheduler: &Arc<Mutex<Scheduler>>,
    link: &str,
    app: Option<&AppChoice>,
    dir: Direction,
    bytes: usize,
) {
    let wait = {
        let mut sched = lock(scheduler);
        let link_wait = sched.limits.reserve(link, dir, bytes);
        let app_wait = app.map_or(0.0, |a| sched.limits.reserve_app(&a.id, dir, bytes));
        link_wait.max(app_wait)
    };
    if wait > 0.0 {
        tokio::time::sleep(Duration::from_secs_f64(wait)).await;
    }
}

fn record(scheduler: &Arc<Mutex<Scheduler>>, lease: Lease, dir: Direction, bytes: usize) {
    lock(scheduler).record(lease, dir, bytes as u64);
}

fn release(scheduler: &Arc<Mutex<Scheduler>>, lease: Lease) {
    lock(scheduler).release(lease);
}
