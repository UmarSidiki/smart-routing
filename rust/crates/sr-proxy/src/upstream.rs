//! Client side of SOCKS5 and HTTP CONNECT: reach a destination through another proxy, such as a
//! phone sharing its mobile data.

use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::time::Duration;

use base64::Engine as _;
use sr_config::{ProxyConfig, ProxyKind};

use crate::http;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub name: String,
    pub kind: ProxyKind,
    pub addr: SocketAddr,
    pub auth: Option<(String, String)>,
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
            addr: c.addr,
            auth,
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

/// Open a connection to `target` through the upstream proxy.
pub fn connect(up: &Upstream, target: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
    let mut s = TcpStream::connect_timeout(&up.addr, timeout).map_err(|e| {
        // "Refused" here means the proxy app is not listening: a link problem, not the site's answer.
        let kind = match e.kind() {
            io::ErrorKind::ConnectionRefused => io::ErrorKind::Other,
            k => k,
        };
        io::Error::new(
            kind,
            format!("the proxy at {} did not answer: {e}", up.addr),
        )
    })?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    s.set_nodelay(true)?;
    match up.kind {
        ProxyKind::Socks5 => socks5(&mut s, up.auth.as_ref(), target)?,
        ProxyKind::Http => http_connect(&mut s, up.auth.as_ref(), target)?,
    }
    s.set_read_timeout(None)?;
    s.set_write_timeout(None)?;
    Ok(s)
}

fn socks5(
    s: &mut TcpStream,
    auth: Option<&(String, String)>,
    target: SocketAddr,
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
    match target.ip() {
        IpAddr::V4(a) => {
            req.push(1);
            req.extend(a.octets());
        }
        IpAddr::V6(a) => {
            req.push(4);
            req.extend(a.octets());
        }
    }
    req.extend(target.port().to_be_bytes());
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
    target: SocketAddr,
) -> io::Result<()> {
    let mut req = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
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
    connect(up, "1.1.1.1:443".parse().expect("literal"), timeout).is_ok()
}

#[cfg(test)]
mod tests;
