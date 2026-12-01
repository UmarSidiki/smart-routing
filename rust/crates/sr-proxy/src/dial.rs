use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use sr_platform::Pinned;

use crate::upstream::{self, Upstream};

/// Opens connections through one named link. A trait so the proxy is tested without real links.
pub trait Dialer: Send + Sync {
    fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<SocketAddr>>;
    fn dial(&self, link: &str, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream>;
}

/// Real dialer: the platform pins each connection to its link, and links named after a
/// configured upstream proxy go through that proxy instead.
pub struct PlatformDialer {
    pinned: Arc<Pinned>,
    upstreams: HashMap<String, Upstream>,
}

impl PlatformDialer {
    pub fn new(pinned: Arc<Pinned>, upstreams: impl IntoIterator<Item = Upstream>) -> Self {
        Self {
            pinned,
            upstreams: upstreams.into_iter().map(|u| (u.name.clone(), u)).collect(),
        }
    }
}

impl Dialer for PlatformDialer {
    fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
        Ok((host, port).to_socket_addrs()?.collect())
    }

    fn dial(&self, link: &str, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
        match self.upstreams.get(link) {
            Some(up) => upstream::connect(up, addr, timeout),
            None => self.pinned.dial(link, addr, timeout),
        }
    }
}

#[cfg(test)]
mod tests {
    use sr_config::ProxyKind;

    use super::*;

    #[test]
    fn a_link_named_after_an_upstream_goes_through_it() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy_addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut s, _) = l.accept().unwrap();
            let mut b = [0u8; 3];
            s.read_exact(&mut b).unwrap();
            s.write_all(&[5, 0]).unwrap();
            let mut r = [0u8; 10];
            s.read_exact(&mut r).unwrap();
            s.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
        });
        let up = Upstream {
            name: "phone".into(),
            kind: ProxyKind::Socks5,
            addr: proxy_addr,
            auth: None,
        };
        let d = PlatformDialer::new(Arc::new(Pinned::new(sr_platform::host())), [up]);
        assert!(d
            .dial(
                "phone",
                "9.9.9.9:443".parse().unwrap(),
                Duration::from_secs(2)
            )
            .is_ok());
        assert!(d
            .dial(
                "no-such-link",
                "9.9.9.9:443".parse().unwrap(),
                Duration::from_secs(1)
            )
            .is_err());
    }
}
