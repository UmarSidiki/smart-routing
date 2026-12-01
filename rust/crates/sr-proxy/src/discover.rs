//! Find a phone proxy: look at each connected link's gateway for something answering on the usual
//! proxy ports. This only reports. Nothing is used until the person adds it, because a stranger's
//! network could run a proxy on the same port.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::thread;
use std::time::Duration;

use sr_config::ProxyKind;
use sr_linux::model::Interface;

pub const PORTS: [u16; 4] = [1080, 8080, 8000, 10808];
const TIMEOUT: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub link: String,
    /// The NetworkManager name or USB serial for the adapter, when one is known.
    pub network: Option<String>,
    pub addr: SocketAddr,
    pub kind: ProxyKind,
}

pub type Dial<'a> = &'a (dyn Fn(&str, SocketAddr, Duration) -> io::Result<TcpStream> + Sync);

/// SOCKS5 greeting with "no authentication": a SOCKS5 server answers `05 xx`.
fn speaks_socks5(s: &mut TcpStream) -> bool {
    let _ = s.set_read_timeout(Some(TIMEOUT));
    let mut reply = [0u8; 2];
    s.write_all(&[5, 1, 0]).is_ok() && s.read_exact(&mut reply).is_ok() && reply[0] == 5
}

/// A real HTTP proxy answers `CONNECT` with 200 (or 407 when it wants a login).
/// A web page or a router's admin panel answers 400, 405 or HTML.
fn speaks_http(s: &mut TcpStream) -> bool {
    let _ = s.set_read_timeout(Some(TIMEOUT));
    let request = "CONNECT 1.1.1.1:443 HTTP/1.1\r\nHost: 1.1.1.1:443\r\n\r\n";
    if s.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut head = Vec::new();
    let mut buf = [0u8; 256];
    while head.len() < 1024 {
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                head.extend_from_slice(&buf[..n]);
                if head.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
        }
    }
    let text = String::from_utf8_lossy(&head);
    let mut parts = text.lines().next().unwrap_or("").split_whitespace();
    let version = parts.next().unwrap_or("");
    let code = parts.next().and_then(|c| c.parse::<u16>().ok());
    version.starts_with("HTTP/") && matches!(code, Some(200) | Some(407))
}

/// Which kind of proxy is listening, confirmed by its own protocol. Nothing that merely accepts
/// a TCP connection counts.
fn identify(link: &str, addr: SocketAddr, dial: Dial<'_>) -> Option<ProxyKind> {
    if let Ok(mut s) = dial(link, addr, TIMEOUT) {
        if speaks_socks5(&mut s) {
            return Some(ProxyKind::Socks5);
        }
    }
    if let Ok(mut s) = dial(link, addr, TIMEOUT) {
        if speaks_http(&mut s) {
            return Some(ProxyKind::Http);
        }
    }
    None
}

fn probe_link(link: &Interface, dial: Dial<'_>) -> Option<Found> {
    let gateway = link.gateway.as_deref()?.parse().ok()?;
    PORTS.iter().find_map(|&port| {
        let addr = SocketAddr::new(gateway, port);
        Some(Found {
            link: link.name.clone(),
            network: None,
            addr,
            kind: identify(&link.name, addr, dial)?,
        })
    })
}

/// One result per usable link, all links probed at the same time.
pub fn scan(links: &[Interface], dial: Dial<'_>) -> Vec<Found> {
    let usable: Vec<&Interface> = links
        .iter()
        .filter(|l| l.candidate && l.is_up() && l.gateway.is_some())
        .collect();
    let mut found: Vec<Found> = thread::scope(|s| {
        let handles: Vec<_> = usable
            .iter()
            .map(|l| s.spawn(|| probe_link(l, dial)))
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    });
    let identity = sr_linux::identity::snapshot();
    for f in &mut found {
        f.network = identity.key(&f.link);
    }
    found
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    fn link(name: &str, gateway: &str) -> Interface {
        Interface {
            name: name.into(),
            state: "UP".into(),
            gateway: Some(gateway.into()),
            candidate: true,
            ..Interface::default()
        }
    }

    #[test]
    fn finds_a_socks_server_and_skips_silent_links() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let open = l.local_addr().unwrap();
        thread::spawn(move || {
            while let Ok((mut s, _)) = l.accept() {
                let mut b = [0u8; 3];
                let _ = s.read_exact(&mut b);
                let _ = s.write_all(&[5, 0]);
            }
        });
        // Every port of "usb0" reaches the listener; "wlan0" refuses everything.
        let dial = move |name: &str, _: SocketAddr, t: Duration| {
            if name == "usb0" {
                TcpStream::connect_timeout(&open, t)
            } else {
                Err(io::ErrorKind::ConnectionRefused.into())
            }
        };
        let found = scan(
            &[link("usb0", "127.0.0.1"), link("wlan0", "127.0.0.2")],
            &dial,
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].link, "usb0");
        assert_eq!(found[0].kind, ProxyKind::Socks5);
        assert_eq!(found[0].addr.port(), 1080);
    }

    #[test]
    fn links_without_a_gateway_are_not_probed() {
        let mut l = link("eth0", "10.0.0.1");
        l.gateway = None;
        let dial = |_: &str, _: SocketAddr, _: Duration| -> io::Result<TcpStream> {
            panic!("must not dial")
        };
        assert!(scan(&[l], &dial).is_empty());
    }

    /// A server that answers every request with this status line.
    fn reply_server(status: &'static str) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        thread::spawn(move || {
            for stream in l.incoming().flatten() {
                thread::spawn(move || {
                    let mut s = stream;
                    let mut buf = [0u8; 512];
                    let _ = s.read(&mut buf);
                    let _ =
                        s.write_all(format!("{status}\r\nContent-Length: 0\r\n\r\n").as_bytes());
                });
            }
        });
        addr
    }

    fn dial_local(addr: SocketAddr) -> ProxyKind {
        let dial = |_: &str, a: SocketAddr, t: Duration| TcpStream::connect_timeout(&a, t);
        identify("wlan0", addr, &dial).expect("recognised")
    }

    #[test]
    fn an_http_proxy_is_confirmed_by_a_connect() {
        let addr = reply_server("HTTP/1.1 200 Connection Established");
        assert_eq!(dial_local(addr), ProxyKind::Http);
    }

    #[test]
    fn a_proxy_that_wants_a_login_still_counts() {
        let addr = reply_server("HTTP/1.1 407 Proxy Authentication Required");
        assert_eq!(dial_local(addr), ProxyKind::Http);
    }

    #[test]
    fn a_web_page_on_a_proxy_port_is_not_a_proxy() {
        let addr = reply_server("HTTP/1.1 400 Bad Request");
        let dial = |_: &str, a: SocketAddr, t: Duration| TcpStream::connect_timeout(&a, t);
        assert_eq!(identify("wlan0", addr, &dial), None);
    }
}
