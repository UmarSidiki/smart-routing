use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use sr_core::family::Family;
use sr_core::limits::Direction;
use sr_core::scheduler::{Lease, Scheduler, SlotId};

use crate::dial::Dialer;
use crate::http::{self, Head};
use crate::socks5::{self, Addr, Request};

const FAIL_COOLDOWN_SECS: f64 = 10.0;
/// A link that has no route or no address right now is left alone a little longer.
const NO_PATH_COOLDOWN_SECS: f64 = 15.0;
const COPY_BUF: usize = 32 << 10;

pub struct Proxy {
    scheduler: Arc<Mutex<Scheduler>>,
    dialer: Arc<dyn Dialer>,
    connect_timeout: Duration,
}

fn lock(m: &Mutex<Scheduler>) -> MutexGuard<'_, Scheduler> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Proxy {
    pub fn new(
        scheduler: Arc<Mutex<Scheduler>>,
        dialer: Arc<dyn Dialer>,
        connect_timeout: Duration,
    ) -> Self {
        Self {
            scheduler,
            dialer,
            connect_timeout,
        }
    }

    /// Accept connections forever, one thread each.
    pub fn serve(self: &Arc<Self>, listener: TcpListener) {
        self.serve_until(listener, &AtomicBool::new(false));
    }

    /// Like `serve`, but returns once `stop` is set and [`wake`] has been called with the
    /// listener's address. `accept` blocks, so a new connection is taken the moment it arrives.
    pub fn serve_until(self: &Arc<Self>, listener: TcpListener, stop: &AtomicBool) {
        for stream in listener.incoming() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            match stream {
                Ok(stream) => {
                    let me = Arc::clone(self);
                    thread::spawn(move || {
                        let _ = me.handle(stream);
                    });
                }
                // Out of file handles or similar: wait a moment instead of spinning.
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        }
    }

    /// Addresses to try, in the family the scheduler wants: IPv6 only when it can be balanced.
    fn candidates(&self, req: &Request) -> io::Result<Vec<SocketAddr>> {
        let all = match &req.addr {
            Addr::Ip(ip) => vec![SocketAddr::new(*ip, req.port)],
            Addr::Domain(host) => self.dialer.resolve(host, req.port)?,
        };
        let v6_ok = lock(&self.scheduler).v6_allowed();
        let (v6, v4): (Vec<_>, Vec<_>) = all.into_iter().partition(SocketAddr::is_ipv6);
        let ordered = if v6_ok {
            [v6, v4].concat()
        } else if v4.is_empty() {
            v6
        } else {
            v4
        };
        if ordered.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no address"));
        }
        Ok(ordered)
    }

    /// Open a request: a name goes to a phone proxy so the phone resolves it; otherwise the
    /// address is resolved here and tried family by family.
    fn open(&self, req: &Request) -> Result<(TcpStream, Lease, String), u8> {
        if let Addr::Domain(host) = &req.addr {
            if self.dialer.has_upstream() {
                return self.connect_domain(host, req.port);
            }
        }
        let addrs = self.candidates(req).map_err(|_| socks5::REP_UNREACHABLE)?;
        self.connect(&addrs)
    }

    /// Remote DNS: the name travels to the proxy, so a phone's mobile DNS is used.
    fn connect_domain(&self, host: &str, port: u16) -> Result<(TcpStream, Lease, String), u8> {
        let mut code = socks5::REP_UNREACHABLE;
        for family in [Family::V4, Family::V6] {
            let mut skip: Vec<SlotId> = Vec::new();
            loop {
                let (lease, name) = {
                    let mut s = lock(&self.scheduler);
                    let Some(lease) = s.acquire(family, &skip, None) else {
                        break;
                    };
                    (lease, s.slot_name(lease.slot).unwrap_or_default())
                };
                match self
                    .dialer
                    .dial_host(&name, host, port, self.connect_timeout)
                {
                    Ok(stream) => return Ok((stream, lease, name)),
                    Err(e) => {
                        let mut s = lock(&self.scheduler);
                        s.release(lease);
                        if e.kind() == io::ErrorKind::ConnectionRefused {
                            return Err(socks5::REP_REFUSED);
                        }
                        s.report_failure(lease.slot, family, cooldown_after(&e));
                        if matches!(
                            e.kind(),
                            io::ErrorKind::TimedOut | io::ErrorKind::HostUnreachable
                        ) {
                            s.report_timeout(lease.slot, family);
                        }
                        drop(s);
                        skip.push(lease.slot);
                        code = socks5::REP_UNREACHABLE;
                    }
                }
            }
        }
        Err(code)
    }

    /// Connect to the first address of each family in turn (so a dead IPv6 path falls back to
    /// IPv4), picking a link per attempt and moving to another link when one fails.
    fn connect(&self, addrs: &[SocketAddr]) -> Result<(TcpStream, Lease, String), u8> {
        let mut code = socks5::REP_UNREACHABLE;
        let mut tried = Vec::new();
        for addr in addrs {
            let family = Family::of(&addr.ip());
            if tried.contains(&family) {
                continue;
            }
            tried.push(family);
            match self.connect_family(*addr, family) {
                Ok(found) => return Ok(found),
                Err(c) => code = c,
            }
        }
        Err(code)
    }

    fn connect_family(
        &self,
        addr: SocketAddr,
        family: Family,
    ) -> Result<(TcpStream, Lease, String), u8> {
        let mut skip: Vec<SlotId> = Vec::new();
        let mut code = socks5::REP_UNREACHABLE;
        loop {
            let (lease, name) = {
                let mut s = lock(&self.scheduler);
                let Some(lease) = s.acquire(family, &skip, None) else {
                    return Err(code);
                };
                (lease, s.slot_name(lease.slot).unwrap_or_default())
            };
            match self.dialer.dial(&name, addr, self.connect_timeout) {
                Ok(stream) => return Ok((stream, lease, name)),
                Err(e) => {
                    let mut s = lock(&self.scheduler);
                    s.release(lease);
                    if e.kind() == io::ErrorKind::ConnectionRefused {
                        // The destination said no. Another link would hear the same, and this
                        // link did nothing wrong.
                        return Err(socks5::REP_REFUSED);
                    }
                    s.report_failure(lease.slot, family, cooldown_after(&e));
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::HostUnreachable
                    ) {
                        s.report_timeout(lease.slot, family);
                    }
                    skip.push(lease.slot);
                    code = socks5::REP_UNREACHABLE;
                }
            }
        }
    }

    /// One byte tells the protocols apart: SOCKS5 starts with 5, HTTP with a letter.
    pub fn handle(&self, client: TcpStream) -> io::Result<()> {
        let mut first = [0u8; 1];
        if client.peek(&mut first)? == 0 {
            return Ok(());
        }
        if first[0] == 5 {
            self.handle_socks(client)
        } else {
            self.handle_http(client)
        }
    }

    fn handle_http(&self, mut client: TcpStream) -> io::Result<()> {
        let head = http::read_head(&mut client)?;
        let reply = |c: &mut TcpStream, status: &str, body: &str| {
            c.write_all(http::response(status, "text/plain", body).as_bytes())
        };
        let (host, port, forward) = match http::parse(&head) {
            Head::Connect { host, port } => (host, port, None),
            Head::Forward { host, port, head } => (host, port, Some(head)),
            Head::Stats => {
                return client.write_all(
                    http::response("200 OK", "application/json", &self.stats_json()).as_bytes(),
                )
            }
            Head::Unsupported => {
                return reply(
                    &mut client,
                    "501 Not Implemented",
                    "send CONNECT for https, an absolute http:// request, or GET /stats",
                )
            }
        };
        let req = Request {
            addr: host.parse().map_or_else(|_| Addr::Domain(host), Addr::Ip),
            port,
        };
        let Ok((remote, lease, name)) = self.open(&req) else {
            return reply(
                &mut client,
                "502 Bad Gateway",
                "no link could reach the destination",
            );
        };
        let started = match forward {
            None => client.write_all(http::ESTABLISHED.as_bytes()),
            // The rewritten head goes first; the body, if any, follows through the pipe.
            Some(head) => (&remote).write_all(head.as_bytes()),
        };
        if started.is_ok() {
            self.pipe(&client, &remote, lease, &name);
        }
        lock(&self.scheduler).release(lease);
        started
    }

    /// Live numbers per link, for `GET /stats`.
    fn stats_json(&self) -> String {
        let links: Vec<_> = lock(&self.scheduler)
            .snapshot()
            .into_iter()
            .filter(|s| s.present)
            .map(|s| {
                serde_json::json!({
                    "name": s.name, "state": format!("{:?}", s.state[0]), "weight": s.weight[0],
                    "active": s.active, "total": s.total, "failed": s.failed,
                    "bytes_in": s.bytes_in, "bytes_out": s.bytes_out,
                    "rate_in": s.rate_in, "rate_out": s.rate_out, "limit_mbit": s.limit_mbit,
                })
            })
            .collect();
        serde_json::json!({ "links": links }).to_string()
    }

    fn handle_socks(&self, mut client: TcpStream) -> io::Result<()> {
        let offered = socks5::read_greeting(&mut client)?;
        client.write_all(&socks5::method_reply(offered))?;
        if !offered {
            return Ok(());
        }
        let req = match socks5::read_request(&mut client) {
            Ok(r) => r,
            Err(Ok(code)) => return client.write_all(&socks5::reply(code, None)),
            Err(Err(e)) => return Err(e),
        };
        let (remote, lease, name) = match self.open(&req) {
            Ok(x) => x,
            Err(code) => return client.write_all(&socks5::reply(code, None)),
        };
        client.write_all(&socks5::reply(socks5::REP_OK, remote.local_addr().ok()))?;
        self.pipe(&client, &remote, lease, &name);
        lock(&self.scheduler).release(lease);
        Ok(())
    }

    fn pipe(&self, client: &TcpStream, remote: &TcpStream, lease: Lease, link: &str) {
        thread::scope(|s| {
            s.spawn(|| self.copy(remote, client, lease, link, Direction::Down));
            self.copy(client, remote, lease, link, Direction::Up);
        });
    }

    /// Copy until EOF or error, pacing to the link's cap and counting bytes for the scheduler.
    fn copy(
        &self,
        mut from: &TcpStream,
        mut to: &TcpStream,
        lease: Lease,
        link: &str,
        dir: Direction,
    ) {
        let mut buf = vec![0u8; COPY_BUF];
        loop {
            let n = match from.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            let wait = {
                let mut s = lock(&self.scheduler);
                s.record(lease, dir, n as u64);
                s.limits.reserve(link, dir, n)
            };
            if wait > 0.0 {
                thread::sleep(Duration::from_secs_f64(wait));
            }
            if to.write_all(&buf[..n]).is_err() {
                break;
            }
        }
        let _ = to.shutdown(Shutdown::Write);
        let _ = from.shutdown(Shutdown::Read);
    }
}

/// How long to keep new flows off a link after a dial through it failed.
fn cooldown_after(e: &io::Error) -> f64 {
    match e.kind() {
        io::ErrorKind::NetworkUnreachable
        | io::ErrorKind::NetworkDown
        | io::ErrorKind::AddrNotAvailable => NO_PATH_COOLDOWN_SECS,
        _ => FAIL_COOLDOWN_SECS,
    }
}

/// Unblock a listener waiting in [`Proxy::serve_until`] once its stop flag is set.
pub fn wake(addr: SocketAddr) {
    let mut target = addr;
    if target.ip().is_unspecified() {
        target.set_ip(match addr {
            SocketAddr::V4(_) => Ipv4Addr::LOCALHOST.into(),
            SocketAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
        });
    }
    let _ = TcpStream::connect_timeout(&target, Duration::from_millis(500));
}

#[cfg(test)]
mod tests;
