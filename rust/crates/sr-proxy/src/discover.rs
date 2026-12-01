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
    pub addr: SocketAddr,
    pub kind: ProxyKind,
}

pub type Dial<'a> = &'a (dyn Fn(&str, SocketAddr, Duration) -> io::Result<TcpStream> + Sync);

/// SOCKS5 greeting with "no authentication": a SOCKS5 server answers `05 xx`.
fn sniff(mut s: TcpStream) -> ProxyKind {
    let _ = s.set_read_timeout(Some(TIMEOUT));
    let mut reply = [0u8; 2];
    let socks =
        s.write_all(&[5, 1, 0]).is_ok() && s.read_exact(&mut reply).is_ok() && reply[0] == 5;
    if socks {
        ProxyKind::Socks5
    } else {
        ProxyKind::Http
    }
}

fn probe_link(link: &Interface, dial: Dial<'_>) -> Option<Found> {
    let gateway = link.gateway.as_deref()?.parse().ok()?;
    PORTS.iter().find_map(|&port| {
        let addr = SocketAddr::new(gateway, port);
        let stream = dial(&link.name, addr, TIMEOUT).ok()?;
        Some(Found {
            link: link.name.clone(),
            addr,
            kind: sniff(stream),
        })
    })
}

/// One result per usable link, all links probed at the same time.
pub fn scan(links: &[Interface], dial: Dial<'_>) -> Vec<Found> {
    let usable: Vec<&Interface> = links
        .iter()
        .filter(|l| l.candidate && l.is_up() && l.gateway.is_some())
        .collect();
    thread::scope(|s| {
        let handles: Vec<_> = usable
            .iter()
            .map(|l| s.spawn(|| probe_link(l, dial)))
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    })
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
}
