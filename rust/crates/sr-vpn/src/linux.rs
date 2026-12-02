use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::num::NonZeroU32;
use std::pin::Pin;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use ipstack::{IpStack, IpStackConfig, IpStackStream, IpStackTcpStream, IpStackUdpStream};
use sr_core::family::Family;
use sr_core::limits::Direction;
use sr_core::scheduler::{Lease, Scheduler};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream as TokioTcp;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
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

fn routes_on(adapter: &str, with_ipv6: bool) -> Result<(), String> {
    for args in crate::route_commands_for(adapter, with_ipv6) {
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

fn routes_off(adapter: &str) -> Result<(), String> {
    for args in crate::cleanup_commands_for(adapter) {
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

/// ipstack expects one IP packet per read and writes whole packets, but a duplex stream is just
/// bytes. This adapter keeps the packet boundaries the TUN device gives us.
struct PacketIo {
    inbound: UnboundedReceiver<Vec<u8>>,
    current: Option<Vec<u8>>,
    pos: usize,
    outbound: UnboundedSender<Vec<u8>>,
    out_buf: Vec<u8>,
}

fn packet_len(buf: &[u8]) -> Option<usize> {
    match buf.first()? >> 4 {
        4 if buf.len() >= 4 => Some(u16::from_be_bytes([buf[2], buf[3]]) as usize),
        4 => None,
        6 if buf.len() >= 6 => Some(40 + u16::from_be_bytes([buf[4], buf[5]]) as usize),
        6 => None,
        _ => Some(0),
    }
}

impl AsyncRead for PacketIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            if let Some(packet) = &this.current {
                let rest = &packet[this.pos..];
                let n = rest.len().min(buf.remaining());
                buf.put_slice(&rest[..n]);
                this.pos += n;
                if this.pos == packet.len() {
                    this.current = None;
                    this.pos = 0;
                }
                return Poll::Ready(Ok(()));
            }
            match this.inbound.poll_recv(cx) {
                Poll::Ready(Some(packet)) => {
                    this.current = Some(packet);
                    this.pos = 0;
                }
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl AsyncWrite for PacketIo {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        this.out_buf.extend_from_slice(data);
        while let Some(len) = packet_len(&this.out_buf) {
            if !(20..=65_535).contains(&len) {
                this.out_buf.clear();
                return Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "bad IP packet length",
                )));
            }
            if this.out_buf.len() < len {
                break;
            }
            let packet: Vec<u8> = this.out_buf.drain(..len).collect();
            if this.outbound.send(packet).is_err() {
                return Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "the adapter is gone",
                )));
            }
        }
        Poll::Ready(Ok(data.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

fn packet_io(device: Arc<tun_rs::AsyncDevice>) -> PacketIo {
    let (in_tx, inbound) = unbounded_channel::<Vec<u8>>();
    let (outbound, mut out_rx) = unbounded_channel::<Vec<u8>>();
    {
        let device = Arc::clone(&device);
        tokio::spawn(async move {
            let mut buf = vec![0u8; crate::MTU as usize];
            loop {
                match device.recv(&mut buf).await {
                    Ok(0) | Err(_) => return,
                    Ok(n) => {
                        if in_tx.send(buf[..n].to_vec()).is_err() {
                            return;
                        }
                    }
                }
            }
        });
    }
    tokio::spawn(async move {
        while let Some(packet) = out_rx.recv().await {
            if device.send(&packet).await.is_err() {
                return;
            }
        }
    });
    PacketIo {
        inbound,
        current: None,
        pos: 0,
        outbound,
        out_buf: Vec::new(),
    }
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
    let mut stack = IpStack::new(config, packet_io(device));

    let names: Vec<String> = lock(&options.scheduler)
        .snapshot()
        .into_iter()
        .filter(|s| s.present)
        .map(|s| s.name)
        .collect();
    if options.add_routes {
        let _ = sr_linux::sysctl::apply(
            std::path::Path::new(sr_linux::sysctl::SYSTEM_ROOT),
            std::path::Path::new(sr_linux::sysctl::BACKUP),
            &names,
        );
    }
    let v6 = lock(&options.scheduler).v6_allowed();
    if options.add_routes {
        if let Err(e) = routes_on(&adapter, v6) {
            (options.log)(&format!("VPN routes not set: {e}"));
            let _ = routes_off(&adapter);
            return Err(e);
        }
        (options.log)("VPN mode on: every app now uses the best connection");
    } else {
        (options.log)(&format!("{adapter} is ready for the phone proxy"));
    }

    let monitor = if options.add_routes {
        let options = Arc::clone(&options);
        let stop = Arc::clone(&stop);
        Some(tokio::spawn(async move { monitor(options, stop).await }))
    } else {
        None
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
    if let Some(monitor) = monitor {
        monitor.abort();
    }
    if options.add_routes {
        let _ = routes_off(&adapter);
        let _ = sr_linux::sysctl::restore(
            std::path::Path::new(sr_linux::sysctl::SYSTEM_ROOT),
            std::path::Path::new(sr_linux::sysctl::BACKUP),
        );
        (options.log)("VPN mode off");
    } else {
        let _ = run_ip(&["link".into(), "del".into(), adapter]);
    }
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
                let _ = routes_off(&options.adapter);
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
    let forced = options.forced_link.as_ref();
    let allowed: Option<std::collections::HashSet<String>> = forced
        .map(|link| std::iter::once(link.clone()).collect())
        .or_else(|| {
            rule.filter(|r| !r.allowed.is_empty())
                .map(|r| r.allowed.iter().cloned().collect())
        });
    let backup = if forced.is_some() {
        None
    } else {
        rule.and_then(|r| r.backup.as_deref())
    };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn ipv4(total: u16) -> Vec<u8> {
        let mut p = vec![0u8; total as usize];
        p[0] = 0x45;
        p[2..4].copy_from_slice(&total.to_be_bytes());
        p
    }

    fn ipv6(payload: u16) -> Vec<u8> {
        let mut p = vec![0u8; 40 + payload as usize];
        p[0] = 0x60;
        p[4..6].copy_from_slice(&payload.to_be_bytes());
        p
    }

    #[test]
    fn packet_lengths_need_a_full_header_and_a_sane_total() {
        assert_eq!(packet_len(&ipv4(20)), Some(20));
        assert_eq!(packet_len(&ipv6(8)), Some(48));
        assert_eq!(packet_len(&[0x45]), None, "header not complete yet");
        assert_eq!(packet_len(&[0x60]), None);
        assert_eq!(packet_len(&[0x00]), Some(0));
    }

    #[tokio::test]
    async fn writes_keep_one_packet_per_send_and_reads_return_one_at_a_time() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let (in_tx, inbound) = unbounded_channel::<Vec<u8>>();
        let (outbound, mut out_rx) = unbounded_channel::<Vec<u8>>();
        let mut io = PacketIo {
            inbound,
            current: None,
            pos: 0,
            outbound,
            out_buf: Vec::new(),
        };
        let first = ipv4(20);
        let second = ipv6(8);
        io.write_all(&[first.clone(), second.clone()].concat())
            .await
            .unwrap();
        assert_eq!(out_rx.recv().await.unwrap(), first);
        assert_eq!(out_rx.recv().await.unwrap(), second);

        in_tx.send(first.clone()).unwrap();
        in_tx.send(second.clone()).unwrap();
        let mut buf = [0u8; 128];
        let n = io.read(&mut buf).await.unwrap();
        assert_eq!(n, first.len());
        assert_eq!(&buf[..n], &first[..]);
        let n = io.read(&mut buf).await.unwrap();
        assert_eq!(n, second.len());
        assert_eq!(&buf[..n], &second[..]);
    }
}
