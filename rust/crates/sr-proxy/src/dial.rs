use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use sr_platform::Pinned;

use crate::upstream::{self, Upstream};

/// Opens connections through one named link. A trait so the proxy is tested without real links.
pub trait Dialer: Send + Sync {
    fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<SocketAddr>>;
    fn dial(&self, link: &str, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream>;

    /// True when the link is an upstream proxy. Its `dial_host` can resolve names itself, which
    /// keeps a phone's mobile DNS working for a browser behind the local proxy.
    fn is_upstream(&self, _link: &str) -> bool {
        false
    }

    fn has_upstream(&self) -> bool {
        false
    }

    /// Dial a name. The default resolves it here; an upstream link passes it on instead.
    fn dial_host(
        &self,
        link: &str,
        host: &str,
        port: u16,
        timeout: Duration,
    ) -> io::Result<TcpStream> {
        let addr = (host, port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no address"))?;
        self.dial(link, addr, timeout)
    }
}

/// The upstream proxies by name. Shared with the engine, which refreshes it every round, so a
/// proxy added or edited in the config is used without restarting anything.
pub type UpstreamTable = Arc<RwLock<HashMap<String, Upstream>>>;

pub fn upstream_table(upstreams: impl IntoIterator<Item = Upstream>) -> UpstreamTable {
    let table = UpstreamTable::default();
    set_upstreams(&table, upstreams);
    table
}

/// Replace the table's contents.
pub fn set_upstreams(table: &UpstreamTable, upstreams: impl IntoIterator<Item = Upstream>) {
    let fresh = upstreams.into_iter().map(|u| (u.name.clone(), u)).collect();
    *table.write().unwrap_or_else(|e| e.into_inner()) = fresh;
}

/// Real dialer: the platform pins each connection to its link, and links named after a
/// configured upstream proxy go through that proxy instead.
pub struct PlatformDialer {
    pinned: Arc<Pinned>,
    upstreams: UpstreamTable,
}

impl PlatformDialer {
    pub fn new(pinned: Arc<Pinned>, upstreams: UpstreamTable) -> Self {
        Self { pinned, upstreams }
    }
}

impl Dialer for PlatformDialer {
    fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
        Ok((host, port).to_socket_addrs()?.collect())
    }

    fn dial(&self, link: &str, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
        let up = self
            .upstreams
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(link)
            .cloned();
        match up {
            Some(up) => match up.via.as_deref() {
                Some(via) => upstream::connect_via(&up, addr, timeout, via, &self.pinned),
                None => upstream::connect(&up, addr, timeout),
            },
            None => self.pinned.dial(link, addr, timeout),
        }
    }

    fn is_upstream(&self, link: &str) -> bool {
        self.upstreams
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(link)
    }

    fn has_upstream(&self) -> bool {
        !self
            .upstreams
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    fn dial_host(
        &self,
        link: &str,
        host: &str,
        port: u16,
        timeout: Duration,
    ) -> io::Result<TcpStream> {
        let up = self
            .upstreams
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(link)
            .cloned();
        match up {
            Some(up) => match up.via.as_deref() {
                Some(via) => {
                    upstream::connect_host_via(&up, host, port, timeout, via, &self.pinned)
                }
                None => upstream::connect_host(&up, host, port, timeout),
            },
            None => {
                let addr = (host, port)
                    .to_socket_addrs()?
                    .next()
                    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no address"))?;
                self.pinned.dial(link, addr, timeout)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use sr_config::ProxyKind;

    use super::*;

    /// A one-shot SOCKS5 proxy on loopback that accepts any CONNECT.
    fn fake_socks5() -> SocketAddr {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut s, _) = l.accept().unwrap();
            let mut b = [0u8; 3];
            s.read_exact(&mut b).unwrap();
            s.write_all(&[5, 0]).unwrap();
            let mut r = [0u8; 10];
            s.read_exact(&mut r).unwrap();
            s.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
            // Stay open until the client hangs up, as a real proxy would.
            let _ = s.read(&mut [0u8; 1]);
        });
        addr
    }

    fn upstream(addr: SocketAddr, via: Option<&str>) -> Upstream {
        Upstream {
            name: "phone".into(),
            kind: ProxyKind::Socks5,
            addr,
            auth: None,
            via: via.map(Into::into),
        }
    }

    fn dialer(table: &UpstreamTable) -> PlatformDialer {
        PlatformDialer::new(Arc::new(Pinned::new(sr_platform::host())), table.clone())
    }

    fn target() -> SocketAddr {
        "9.9.9.9:443".parse().unwrap()
    }

    /// No adapter names here: this is about the table, and it runs the same on every OS.
    #[test]
    fn a_link_named_after_an_upstream_goes_through_it_once_added() {
        let table = upstream_table([]);
        let d = dialer(&table);
        assert!(
            d.dial("phone", target(), Duration::from_secs(1)).is_err(),
            "not configured yet"
        );
        set_upstreams(&table, [upstream(fake_socks5(), None)]);
        if let Err(e) = d.dial("phone", target(), Duration::from_secs(2)) {
            panic!("dial through the upstream failed: {e}");
        }
        assert!(d
            .dial("no-such-link", target(), Duration::from_secs(1))
            .is_err());
    }

    /// The hop to the proxy pinned to an adapter (VPN mode). Pinning by adapter is a Linux and
    /// macOS feature (`SO_BINDTODEVICE` / `IP_BOUND_IF`), and so is a loopback with a fixed name.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn the_hop_to_an_upstream_can_be_pinned_to_an_adapter() {
        let lo = if cfg!(target_os = "macos") {
            "lo0"
        } else {
            "lo"
        };
        let table = upstream_table([upstream(fake_socks5(), Some(lo))]);
        if let Err(e) = dialer(&table).dial("phone", target(), Duration::from_secs(2)) {
            panic!("dial through the upstream via {lo} failed: {e}");
        }
    }
}
