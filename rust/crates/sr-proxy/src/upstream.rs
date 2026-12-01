//! Client side of SOCKS5 and HTTP CONNECT: reach a destination through another proxy, such as a
//! phone sharing its mobile data.

use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::time::Duration;

use base64::Engine as _;
use sr_config::{ProxyConfig, ProxyKind};
use sr_platform::Pinned;

use crate::http;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub name: String,
    pub kind: ProxyKind,
    pub addr: SocketAddr,
    pub auth: Option<(String, String)>,
    /// The adapter the proxy itself is reached over, so a VPN `sr0` route cannot swallow the hop.
    pub via: Option<String>,
}

impl From<&ProxyConfig> for Upstream {
    fn from(c: &ProxyConfig) -> Self {
        let auth = c
            .user
            .clone()
            .map(|u| (u, c.pass.clone().unwrap_or_default()));
        Self {
            name: c.name.clone(),
            kind: c.kind,
            addr: c
                .addr
                .unwrap_or_else(|| std::net::SocketAddr::from(([127, 0, 0, 1], c.port))),
            auth,
            via: c.via.clone(),
        }
    }
}

/// The proxy itself failed (no answer, login refused, bad reply): the link is at fault, so the
/// caller tries another link. Only a refusal from the destination is `ConnectionRefused`.
fn fail(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

/// SOCKS5 reply codes (RFC 1928, section 6) as the error the destination itself would give.
fn socks_error(code: u8) -> io::Error {
    let kind = match code {
        3 => io::ErrorKind::NetworkUnreachable,
        4 => io::ErrorKind::HostUnreachable,
        5 => io::ErrorKind::ConnectionRefused,
        _ => io::ErrorKind::Other,
    };
    io::Error::new(kind, format!("proxy refused the connection (code {code})"))
}

enum Target<'a> {
    Addr(SocketAddr),
    /// A name the proxy resolves itself, so a phone's mobile DNS is used.
    Name(&'a str, u16),
}

impl Target<'_> {
    fn port(&self) -> u16 {
        match self {
            Self::Addr(a) => a.port(),
            Self::Name(_, port) => *port,
        }
    }

    fn authority(&self) -> String {
        match self {
            Self::Addr(a) => a.to_string(),
            Self::Name(host, port) => format!("{host}:{port}"),
        }
    }

    fn socks_bytes(&self, req: &mut Vec<u8>) -> io::Result<()> {
        match self {
            Self::Addr(a) => match a.ip() {
                IpAddr::V4(v4) => {
                    req.push(1);
                    req.extend(v4.octets());
                }
                IpAddr::V6(v6) => {
                    req.push(4);
                    req.extend(v6.octets());
                }
            },
            Self::Name(host, _) => {
                let bytes = host.as_bytes();
                let len =
                    u8::try_from(bytes.len()).map_err(|_| fail("host name too long for SOCKS5"))?;
                req.push(3);
                req.push(len);
                req.extend(bytes);
            }
        }
        req.extend(self.port().to_be_bytes());
        Ok(())
    }
}

/// Open a connection to `target` through the upstream proxy.
pub fn connect(up: &Upstream, target: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
    let s = TcpStream::connect_timeout(&up.addr, timeout).map_err(|e| connect_error(up, e))?;
    finish(s, up, Target::Addr(target), timeout)
}

/// Open a connection to a name; the proxy resolves it (SOCKS5 ATYP 3 / CONNECT host).
pub fn connect_host(
    up: &Upstream,
    host: &str,
    port: u16,
    timeout: Duration,
) -> io::Result<TcpStream> {
    let s = TcpStream::connect_timeout(&up.addr, timeout).map_err(|e| connect_error(up, e))?;
    finish(s, up, Target::Name(host, port), timeout)
}

/// Like [`connect`], but the hop to the proxy is pinned to `via`. Needed in VPN mode, where the
/// `/1` routes would otherwise send the proxy's own address into `sr0`.
pub fn connect_via(
    up: &Upstream,
    target: SocketAddr,
    timeout: Duration,
    via: &str,
    pinned: &Pinned,
) -> io::Result<TcpStream> {
    let s = pinned
        .dial(via, up.addr, timeout)
        .map_err(|e| pinned_error(up, via, e))?;
    finish(s, up, Target::Addr(target), timeout)
}

pub fn connect_host_via(
    up: &Upstream,
    host: &str,
    port: u16,
    timeout: Duration,
    via: &str,
    pinned: &Pinned,
) -> io::Result<TcpStream> {
    let s = pinned
        .dial(via, up.addr, timeout)
        .map_err(|e| pinned_error(up, via, e))?;
    finish(s, up, Target::Name(host, port), timeout)
}

fn connect_error(up: &Upstream, e: io::Error) -> io::Error {
    // "Refused" here means the proxy app is not listening: a link problem, not the site's answer.
    let kind = match e.kind() {
        io::ErrorKind::ConnectionRefused => io::ErrorKind::Other,
        k => k,
    };
    io::Error::new(
        kind,
        format!("the proxy at {} did not answer: {e}", up.addr),
    )
}

fn pinned_error(up: &Upstream, via: &str, e: io::Error) -> io::Error {
    io::Error::other(format!(
        "the proxy at {} via {via} did not answer: {e}",
        up.addr
    ))
}

fn finish(
    mut s: TcpStream,
    up: &Upstream,
    target: Target<'_>,
    timeout: Duration,
) -> io::Result<TcpStream> {
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    s.set_nodelay(true)?;
    match up.kind {
        ProxyKind::Socks5 => socks5(&mut s, up.auth.as_ref(), &target)?,
        ProxyKind::Http => http_connect(&mut s, up.auth.as_ref(), &target)?,
    }
    s.set_read_timeout(None)?;
    s.set_write_timeout(None)?;
    Ok(s)
}

fn socks5(
    s: &mut TcpStream,
    auth: Option<&(String, String)>,
    target: &Target<'_>,
) -> io::Result<()> {
    s.write_all(if auth.is_some() {
        &[5, 2, 0, 2]
    } else {
        &[5, 1, 0]
    })?;
    let mut choice = [0u8; 2];
    s.read_exact(&mut choice)?;
    match (choice, auth) {
        ([5, 0], _) => {}
        ([5, 2], Some((user, pass))) => {
            let (u, p) = (user.as_bytes(), pass.as_bytes());
            let too_long = |b: &[u8]| u8::try_from(b.len()).is_err();
            if too_long(u) || too_long(p) {
                return Err(fail("proxy credentials too long"));
            }
            let mut msg = vec![1, u.len() as u8];
            msg.extend(u);
            msg.push(p.len() as u8);
            msg.extend(p);
            s.write_all(&msg)?;
            let mut ok = [0u8; 2];
            s.read_exact(&mut ok)?;
            if ok[1] != 0 {
                return Err(fail("proxy rejected the username or password"));
            }
        }
        _ => return Err(fail("proxy offered no usable login method")),
    }
    let mut req = vec![5, 1, 0];
    target.socks_bytes(&mut req)?;
    s.write_all(&req)?;
    let mut head = [0u8; 4];
    s.read_exact(&mut head)?;
    if head[1] != 0 {
        return Err(socks_error(head[1]));
    }
    let skip = match head[3] {
        1 => 6,
        4 => 18,
        3 => {
            let mut n = [0u8; 1];
            s.read_exact(&mut n)?;
            n[0] as usize + 2
        }
        _ => return Err(fail("bad proxy reply")),
    };
    io::copy(&mut s.take(skip as u64), &mut io::sink())?;
    Ok(())
}

fn http_connect(
    s: &mut TcpStream,
    auth: Option<&(String, String)>,
    target: &Target<'_>,
) -> io::Result<()> {
    let authority = target.authority();
    let mut req = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some((user, pass)) = auth {
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
        req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes())?;
    let head = http::read_head(s)?;
    let status = head.lines().next().unwrap_or("");
    if status.split_whitespace().nth(1) == Some("200") {
        Ok(())
    } else {
        Err(fail(format!("proxy answered: {status}")))
    }
}

/// True if the upstream can reach the internet: a full handshake to a public address.
pub fn probe(up: &Upstream, timeout: Duration) -> bool {
    match up.via.as_deref() {
        Some(_) => false,
        None => connect(up, "1.1.1.1:443".parse().expect("literal"), timeout).is_ok(),
    }
}

/// A full handshake through the proxy, with the hop pinned to its adapter.
pub fn probe_via(up: &Upstream, timeout: Duration, pinned: &Pinned) -> bool {
    match up.via.as_deref() {
        Some(via) => connect_via(
            up,
            "1.1.1.1:443".parse().expect("literal"),
            timeout,
            via,
            pinned,
        )
        .is_ok(),
        None => probe(up, timeout),
    }
}

#[cfg(test)]
mod tests;
