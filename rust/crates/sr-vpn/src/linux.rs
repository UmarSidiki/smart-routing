use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::num::NonZeroU32;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ipstack::{IpStack, IpStackConfig, IpStackStream, IpStackTcpStream, IpStackUdpStream};
use sr_core::family::Family;
use sr_core::limits::Direction;
use sr_core::scheduler::{Lease, Scheduler};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream as TokioTcp;
use tun_rs::DeviceBuilder;

use crate::{AppChoice, Options};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const UDP_IDLE: Duration = Duration::from_secs(60);
const UDP_IDLE_DNS: Duration = Duration::from_secs(30);
/// A link that says "no route" is left alone a little longer than one that timed out.
const NO_PATH_COOLDOWN: f64 = 15.0;
const FAIL_COOLDOWN: f64 = 10.0;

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
            "ip {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn routes_on(with_ipv6: bool) -> Result<(), String> {
    for args in crate::route_commands(with_ipv6) {
        run_ip(&args)?;
    }
    if !with_ipv6 {
        for net in ["::/1", "8000::/1"] {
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

fn routes_off() -> Result<(), String> {
    for args in crate::cleanup_commands() {
        if args.iter().any(|a| a == "link") {
            continue;
        }
        let _ = run_ip(&args);
    }
    Ok(())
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
        if let Err(e) = runtime.block_on(run(options, flag)) {
            // The error is reported through the log callback.
            let _ = e;
        }
    });
    Ok(Handle {
        stop,
        thread: Some(thread),
    })
}

/// tun-rs hands out packets with `recv`/`send`, while ipstack wants a byte stream. Two tasks
/// copy between the adapter and one end of a duplex pipe; ipstack owns the other end.
fn pump(device: Arc<tun_rs::AsyncDevice>) -> tokio::io::DuplexStream {
    let (stack_side, app_side) = tokio::io::duplex(crate::MTU as usize * 8);
    let (mut reader, mut writer) = tokio::io::split(app_side);
    {
        let device = Arc::clone(&device);
        tokio::spawn(async move {
            let mut buf = vec![0u8; crate::MTU as usize];
            loop {
                match device.recv(&mut buf).await {
                    Ok(0) | Err(_) => return,
                    Ok(n) => {
                        if writer.write_all(&buf[..n]).await.is_err() {
                            return;
                        }
                    }
                }
            }
        });
    }
    tokio::spawn(async move {
        let mut buf = vec![0u8; crate::MTU as usize];
        loop {
            match reader.read(&mut buf).await {
                Ok(0) | Err(_) => return,
                Ok(n) => {
                    if device.send(&buf[..n]).await.is_err() {
                        return;
                    }
                }
            }
        }
    });
    stack_side
}

async fn run(options: Arc<Options>, stop: Arc<AtomicBool>) -> Result<(), String> {
    let _ = run_ip(&["link".into(), "del".into(), crate::ADAPTER.into()]);
    let device = Arc::new(
        DeviceBuilder::new()
            .name(crate::ADAPTER)
            .ipv4(crate::ADDRESS4.parse::<Ipv4Addr>().unwrap(), 24, None)
            .ipv6(crate::ADDRESS6.parse::<Ipv6Addr>().unwrap(), 64)
            .mtu(crate::MTU)
            .enable(true)
            .build_async()
            .map_err(|e| format!("cannot create {}: {e}", crate::ADAPTER))?,
    );
    let mut config = IpStackConfig::default();
    config
        .mtu(crate::MTU)
        .map_err(|e| format!("bad MTU: {e}"))?;
    let mut stack = IpStack::new(config, pump(device));

    let names: Vec<String> = lock(&options.scheduler)
        .snapshot()
        .into_iter()
        .filter(|s| s.present)
        .map(|s| s.name)
        .collect();
    let _ = sr_linux::sysctl::apply(std::path::Path::new("/"), &names);
    let v6 = lock(&options.scheduler).v6_allowed();
    if let Err(e) = routes_on(v6) {
        (options.log)(&format!("VPN routes not set: {e}"));
        let _ = routes_off();
        return Err(e);
    }
    (options.log)("VPN mode on: every app now uses the best connection");

    let monitor = {
        let options = Arc::clone(&options);
        let stop = Arc::clone(&stop);
        tokio::spawn(async move { monitor(options, stop).await })
    };

    loop {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(500)) => {
                if stop.load(Ordering::Relaxed) { break; }
            }
            accepted = stack.accept() => {
                match accepted {
                    Ok(IpStackStream::Tcp(tcp)) => {
                        let options = Arc::clone(&options);
                        let stop = Arc::clone(&stop);
                        tokio::spawn(async move { tcp_flow(tcp, options, stop).await });
                    }
                    Ok(IpStackStream::Udp(udp)) => {
                        let options = Arc::clone(&options);
                        let stop = Arc::clone(&stop);
                        tokio::spawn(async move { udp_flow(udp, options, stop).await });
                    }
                    Ok(IpStackStream::UnknownTransport(mut unknown)) => {
                        if unknown.ip_protocol() == ipstack::IpNumber::ICMP {
                            reply_to_ping(&mut unknown);
                        }
                    }
                    Ok(IpStackStream::UnknownNetwork(_)) => {}
                    Err(_) => break,
                }
            }
        }
    }
    monitor.abort();
    let _ = routes_off();
    let _ = sr_linux::sysctl::restore(std::path::Path::new("/"));
    (options.log)("VPN mode off");
    Ok(())
}

fn reply_to_ping(unknown: &mut ipstack::IpStackUnknownTransport) {
    use etherparse::{Icmpv4Header, Icmpv4Type};
    if !unknown.src_addr().is_ipv4() || unknown.ip_protocol() != ipstack::IpNumber::ICMP {
        return;
    }
    let Ok((header, payload)) = Icmpv4Header::from_slice(unknown.payload()) else {
        return;
    };
    if let Icmpv4Type::EchoRequest(echo) = header.icmp_type {
        let mut reply = Icmpv4Header::new(Icmpv4Type::EchoReply(echo));
        reply.update_checksum(payload);
        let mut bytes = reply.to_bytes().to_vec();
        bytes.extend_from_slice(payload);
        let _ = unknown.send(bytes);
    }
}

/// Keep the adapter, but take its routes away while there is only one working connection.
async fn monitor(options: Arc<Options>, stop: Arc<AtomicBool>) {
    let mut paused = false;
    let mut below_since: Option<Instant> = None;
    let mut above_since: Option<Instant> = None;
    let mut last_switch = Instant::now() - Duration::from_secs(60);
    let mut v6 = lock(&options.scheduler).v6_allowed();
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        if stop.load(Ordering::Relaxed) {
            return;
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
                let _ = routes_on(v6);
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
                let _ = routes_off();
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
                let _ = routes_on(v6);
                paused = false;
                last_switch = now;
                (options.log)("VPN mode resumed");
            }
        }
    }
}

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

/// Pick a link and dial the remote over it, trying another link on a path failure.
async fn dial(
    options: &Arc<Options>,
    remote: SocketAddr,
    app_port: u16,
    rule: Option<&AppChoice>,
) -> Option<(Lease, String, std::net::TcpStream)> {
    let family = if remote.is_ipv4() {
        Family::V4
    } else {
        Family::V6
    };
    let allowed: Option<std::collections::HashSet<String>> = rule
        .filter(|r| !r.allowed.is_empty())
        .map(|r| r.allowed.iter().cloned().collect());
    let backup = rule.and_then(|r| r.backup.as_deref());
    let mut skip = Vec::new();
    loop {
        let lease = lock(&options.scheduler).acquire_app(
            family,
            &skip,
            Some(app_port),
            allowed.as_ref(),
            backup,
        )?;
        let Some(link) = lock(&options.scheduler).slot_name(lease.slot) else {
            release(&options.scheduler, lease);
            return None;
        };
        let dialer = Arc::clone(&options.dialer);
        let name = link.clone();
        let result =
            tokio::task::spawn_blocking(move || dialer.dial(&name, remote, CONNECT_TIMEOUT))
                .await
                .ok()?;
        match result {
            Ok(stream) => return Some((lease, link, stream)),
            Err(e) => {
                release(&options.scheduler, lease);
                if e.kind() == io::ErrorKind::ConnectionRefused {
                    // The destination said no; another link would hear the same.
                    return None;
                }
                let cooldown = match e.kind() {
                    io::ErrorKind::NetworkUnreachable
                    | io::ErrorKind::NetworkDown
                    | io::ErrorKind::AddrNotAvailable => NO_PATH_COOLDOWN,
                    _ => FAIL_COOLDOWN,
                };
                let mut sched = lock(&options.scheduler);
                sched.report_failure(lease.slot, family, cooldown);
                if e.kind() == io::ErrorKind::TimedOut || e.kind() == io::ErrorKind::HostUnreachable
                {
                    sched.report_timeout(lease.slot, family);
                }
                drop(sched);
                skip.push(lease.slot);
            }
        }
    }
}

async fn tcp_flow(mut tcp: IpStackTcpStream, options: Arc<Options>, _stop: Arc<AtomicBool>) {
    let remote = tcp.peer_addr();
    let app_port = tcp.local_addr().port();
    let rule = (options.rule_for)(app_port, remote);
    let Some((lease, link, stream)) = dial(&options, remote, app_port, rule.as_ref()).await else {
        if let Some(rule) = &rule {
            (options.log)(&format!(
                "{} is set to use only {}, which is offline",
                rule.name,
                rule.allowed.join(", ")
            ));
        }
        return;
    };
    if stream.set_nonblocking(true).is_err() {
        release(&options.scheduler, lease);
        return;
    }
    let Ok(mut out) = TokioTcp::from_std(stream) else {
        release(&options.scheduler, lease);
        return;
    };
    let (mut app_rd, mut app_wr) = tokio::io::split(&mut tcp);
    let (mut net_rd, mut net_wr) = tokio::io::split(&mut out);
    let mut up = vec![0u8; 32 << 10];
    let mut down = vec![0u8; 32 << 10];
    loop {
        tokio::select! {
            read = app_rd.read(&mut up) => {
                match read {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pace(&options.scheduler, &link, rule.as_ref(), Direction::Up, n).await;
                        if net_wr.write_all(&up[..n]).await.is_err() {
                            break;
                        }
                        record(&options.scheduler, lease, Direction::Up, n);
                    }
                }
            }
            read = net_rd.read(&mut down) => {
                match read {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pace(&options.scheduler, &link, rule.as_ref(), Direction::Down, n).await;
                        if app_wr.write_all(&down[..n]).await.is_err() {
                            break;
                        }
                        record(&options.scheduler, lease, Direction::Down, n);
                    }
                }
            }
        }
    }
    let _ = net_wr.shutdown().await;
    let _ = app_wr.shutdown().await;
    release(&options.scheduler, lease);
}

fn bind_udp(index: Option<u32>, remote: SocketAddr) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(
        Domain::for_address(remote),
        Type::DGRAM,
        Some(Protocol::UDP),
    )?;
    let index = index.and_then(NonZeroU32::new);
    if remote.is_ipv4() {
        socket.bind_device_by_index_v4(index)?;
    } else {
        socket.bind_device_by_index_v6(index)?;
    }
    let any = if remote.is_ipv4() {
        SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0))
    } else {
        SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0))
    };
    socket.bind(&any.into())?;
    socket.connect(&remote.into())?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

async fn udp_flow(mut udp: IpStackUdpStream, options: Arc<Options>, _stop: Arc<AtomicBool>) {
    let remote = udp.peer_addr();
    let app_port = udp.local_addr().port();
    let family = if remote.is_ipv4() {
        Family::V4
    } else {
        Family::V6
    };
    let rule = (options.rule_for)(app_port, remote);
    let allowed: Option<std::collections::HashSet<String>> = rule
        .as_ref()
        .filter(|r| !r.allowed.is_empty())
        .map(|r| r.allowed.iter().cloned().collect());
    let backup = rule.as_ref().and_then(|r| r.backup.as_deref());
    let Some(lease) =
        lock(&options.scheduler).acquire_app(family, &[], Some(app_port), allowed.as_ref(), backup)
    else {
        return;
    };
    let Some(link) = lock(&options.scheduler).slot_name(lease.slot) else {
        release(&options.scheduler, lease);
        return;
    };
    lock(&options.scheduler).track_udp(lease.slot, app_port);
    let Ok(socket) = bind_udp((options.index_of)(&link), remote) else {
        lock(&options.scheduler).untrack_udp(app_port);
        release(&options.scheduler, lease);
        return;
    };
    let Ok(socket) = tokio::net::UdpSocket::from_std(socket) else {
        lock(&options.scheduler).untrack_udp(app_port);
        release(&options.scheduler, lease);
        return;
    };
    let idle = if remote.port() == 53 {
        UDP_IDLE_DNS
    } else {
        UDP_IDLE
    };
    let timer = tokio::time::sleep(idle);
    tokio::pin!(timer);
    let mut up = vec![0u8; 64 << 10];
    let mut down = vec![0u8; 64 << 10];
    loop {
        tokio::select! {
            _ = &mut timer => break,
            read = udp.read(&mut up) => {
                match read {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pace(&options.scheduler, &link, rule.as_ref(), Direction::Up, n).await;
                        if socket.send(&up[..n]).await.is_err() {
                            break;
                        }
                        record(&options.scheduler, lease, Direction::Up, n);
                        timer.as_mut().reset(tokio::time::Instant::now() + idle);
                    }
                }
            }
            read = socket.recv(&mut down) => {
                match read {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pace(&options.scheduler, &link, rule.as_ref(), Direction::Down, n).await;
                        if udp.write_all(&down[..n]).await.is_err() {
                            break;
                        }
                        record(&options.scheduler, lease, Direction::Down, n);
                        timer.as_mut().reset(tokio::time::Instant::now() + idle);
                    }
                }
            }
        }
    }
    lock(&options.scheduler).untrack_udp(app_port);
    release(&options.scheduler, lease);
}
