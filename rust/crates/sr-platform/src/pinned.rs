use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sr_linux::model::Interface;

use crate::Platform;

const TTL: Duration = Duration::from_secs(5);

struct Snapshot {
    at: Instant,
    links: HashMap<String, (Interface, Option<u32>)>,
}

/// Connects out of a named link. Link details come from commands on macOS and Windows, so they
/// are cached briefly instead of looked up for every connection.
pub struct Pinned {
    platform: Arc<dyn Platform>,
    cache: Mutex<Option<Snapshot>>,
}

impl Pinned {
    pub fn new(platform: Arc<dyn Platform>) -> Self {
        Self {
            platform,
            cache: Mutex::new(None),
        }
    }

    pub fn platform(&self) -> &Arc<dyn Platform> {
        &self.platform
    }

    fn lookup(&self, link: &str) -> Option<(Interface, Option<u32>)> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let stale = cache
            .as_ref()
            .is_none_or(|s| s.at.elapsed() > TTL || !s.links.contains_key(link));
        if stale {
            let links = self
                .platform
                .interfaces()
                .ok()?
                .into_iter()
                .map(|i| {
                    let index = self.platform.interface_index(&i.name);
                    (i.name.clone(), (i, index))
                })
                .collect();
            *cache = Some(Snapshot {
                at: Instant::now(),
                links,
            });
        }
        cache.as_ref()?.links.get(link).cloned()
    }

    pub fn dial(&self, link: &str, addr: SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
        let missing = || io::Error::new(io::ErrorKind::NotFound, format!("link {link} not found"));
        let (iface, index) = self.lookup(link).ok_or_else(missing)?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            let _ = iface;
            crate::dial::dial_via_index(index.ok_or_else(missing)?, addr, timeout)
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = index;
            let own = if addr.is_ipv4() {
                &iface.ipv4
            } else {
                &iface.ipv6
            };
            let ip = own
                .first()
                .and_then(|a| a.parse().ok())
                .ok_or_else(missing)?;
            crate::dial::dial_from_ip(ip, addr, timeout)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use sr_linux::model::RoutePlan;

    use super::*;

    struct Fake;

    impl Platform for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn interfaces(&self) -> Result<Vec<Interface>, String> {
            Ok(vec![Interface {
                name: "lo".into(),
                ipv4: vec!["127.0.0.1".into()],
                ..Interface::default()
            }])
        }
        fn counters(&self, _: &str) -> Option<(u64, u64)> {
            None
        }
        fn interface_index(&self, _: &str) -> Option<u32> {
            Some(1)
        }
        fn can_route(&self) -> bool {
            false
        }
        fn apply(&self, _: &RoutePlan) -> Result<(), String> {
            Err("no".into())
        }
    }

    #[test]
    fn dials_a_known_link_and_rejects_an_unknown_one() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let pinned = Pinned::new(Arc::new(Fake));
        assert!(pinned.dial("lo", addr, Duration::from_secs(2)).is_ok());
        let err = pinned
            .dial("nope", addr, Duration::from_secs(2))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }
}
