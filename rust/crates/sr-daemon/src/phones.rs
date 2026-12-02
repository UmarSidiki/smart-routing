//! Finding phone proxies: each round, every configured proxy gets an address (a fixed one, or
//! the gateway of a network the person trusts) and a status the window shows.

use std::collections::HashSet;

use sr_config::Config;
use sr_linux::identity::Identity;
use sr_linux::model::Interface;

/// The phone proxies for one round.
#[derive(Debug, Default)]
pub struct Resolved {
    /// Proxies with an address this round, and the adapter that reaches them.
    pub proxies: Vec<sr_config::ProxyConfig>,
    /// Adapters kept for a proxy alone.
    pub excluded: HashSet<String>,
    /// How each proxy was looked for, for the window's indicator.
    pub status: Vec<sr_api::ProxyStatus>,
}

/// Give each configured proxy an address for this round: a fixed one, or the gateway of a
/// network the person trusts. The adapter that hosts a phone proxy is kept for it alone.
/// `answers(adapter, addr)` tells whether something listens there. A proxy switched off is
/// left out entirely.
pub fn resolve_proxies(
    config: &Config,
    links: &[Interface],
    identity: &Identity,
    answers: &dyn Fn(&str, std::net::SocketAddr) -> bool,
) -> Resolved {
    use sr_api::{ProxyFind, ProxyStatus};
    let mut out = Resolved::default();
    let checked = crate::service::unix_now();
    // A proxy switched off is not looked for, and its phone's connection is shared like any
    // other instead of being kept for it.
    for proxy in config
        .proxies
        .iter()
        .filter(|p| config.enabled_for(None, &p.name))
    {
        let adapter = links.iter().find(|i| {
            i.candidate
                && i.is_up()
                && proxy
                    .networks
                    .iter()
                    .any(|n| identity.key(&i.name).as_deref() == Some(n.as_str()) || i.name == *n)
        });
        if let (Some(link), false) = (adapter, proxy.networks.is_empty()) {
            // A trusted proxy network carries only traffic to the proxy, also while the proxy
            // app is not answering: otherwise the tether would flip into sharing and back.
            // (The window says "Kept for …" on that connection; it is not a warning.)
            out.excluded.insert(link.name.clone());
        }
        let network = adapter.map(|link| {
            identity
                .key(&link.name)
                .unwrap_or_else(|| link.name.clone())
        });
        let find = match (proxy.addr, adapter, network) {
            // A fixed address tied to networks is reached over them only: while none is
            // connected it waits, instead of being tried over another connection.
            (Some(_), None, _) if !proxy.networks.is_empty() => ProxyFind::NoNetwork,
            (Some(addr), _, _) => ProxyFind::Fixed { addr },
            (None, None, _) | (None, _, None) => ProxyFind::NoNetwork,
            (None, Some(link), Some(network)) => {
                match link.gateway.as_deref().and_then(|g| g.parse().ok()) {
                    None => ProxyFind::NoAddress { network },
                    Some(gateway) => {
                        let addr = std::net::SocketAddr::new(gateway, proxy.port);
                        if answers(&link.name, addr) {
                            ProxyFind::Found {
                                network,
                                addr,
                                adapter: link.name.clone(),
                            }
                        } else {
                            ProxyFind::NotAnswering { network, addr }
                        }
                    }
                }
            }
        };
        let addr = match &find {
            ProxyFind::Fixed { addr } | ProxyFind::Found { addr, .. } => Some(*addr),
            _ => None,
        };
        out.status.push(ProxyStatus {
            name: proxy.name.clone(),
            find,
            checked,
        });
        let Some(addr) = addr else {
            continue;
        };
        let mut one = proxy.clone();
        one.addr = Some(addr);
        one.via = adapter.map(|link| link.name.clone());
        out.proxies.push(one);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::net::SocketAddr;

    use sr_api::ProxyFind;
    use sr_config::ProxyConfig;

    use super::*;

    fn usb(gateway: Option<&str>) -> Interface {
        Interface {
            name: "usb0".into(),
            state: "UP".into(),
            ipv4: vec!["10.0.0.2".into()],
            gateway: gateway.map(Into::into),
            candidate: true,
            phone: true,
            ..Interface::default()
        }
    }

    fn identity() -> Identity {
        Identity {
            networks: HashMap::from([("usb0".to_owned(), "Pixel USB".to_owned())]),
            serials: HashMap::new(),
        }
    }

    fn config(networks: &[&str], addr: Option<&str>) -> Config {
        Config {
            proxies: vec![ProxyConfig {
                name: "My phone".into(),
                networks: networks.iter().map(|n| (*n).to_owned()).collect(),
                kind: sr_config::ProxyKind::Socks5,
                port: 1080,
                addr: addr.map(|a| a.parse().unwrap()),
                user: None,
                pass: None,
                via: None,
            }],
            ..Config::default()
        }
    }

    fn find(r: &Resolved) -> &ProxyFind {
        &r.status[0].find
    }

    #[test]
    fn a_proxy_that_answers_at_its_networks_gateway_is_found_and_keeps_the_adapter() {
        let asked = std::cell::RefCell::new(Vec::new());
        let answers = |adapter: &str, addr: SocketAddr| {
            asked.borrow_mut().push((adapter.to_owned(), addr));
            true
        };
        let r = resolve_proxies(
            &config(&["Pixel USB"], None),
            &[usb(Some("10.0.0.1"))],
            &identity(),
            &answers,
        );
        let addr: SocketAddr = "10.0.0.1:1080".parse().unwrap();
        assert_eq!(asked.into_inner(), [("usb0".to_owned(), addr)]);
        assert_eq!(
            find(&r),
            &ProxyFind::Found {
                network: "Pixel USB".into(),
                addr,
                adapter: "usb0".into()
            }
        );
        assert_eq!(r.proxies[0].addr, Some(addr));
        assert_eq!(r.proxies[0].via.as_deref(), Some("usb0"));
        assert!(r.excluded.contains("usb0"));
    }

    #[test]
    fn each_reason_it_is_not_found_is_told_apart() {
        let no = |_: &str, _: SocketAddr| false;
        let away = resolve_proxies(&config(&["Pixel USB"], None), &[], &identity(), &no);
        assert_eq!(find(&away), &ProxyFind::NoNetwork);
        assert!(away.proxies.is_empty());

        let bare = resolve_proxies(
            &config(&["Pixel USB"], None),
            &[usb(None)],
            &identity(),
            &no,
        );
        assert_eq!(
            find(&bare),
            &ProxyFind::NoAddress {
                network: "Pixel USB".into()
            }
        );

        let silent = resolve_proxies(
            &config(&["Pixel USB"], None),
            &[usb(Some("10.0.0.1"))],
            &identity(),
            &no,
        );
        assert!(matches!(find(&silent), ProxyFind::NotAnswering { .. }));
        assert!(silent.proxies.is_empty());
        assert!(
            silent.excluded.contains("usb0"),
            "the tether stays kept for the proxy while the app is not answering"
        );
    }

    #[test]
    fn a_proxy_switched_off_is_not_looked_for_and_frees_its_network() {
        let mut c = config(&["Pixel USB"], None);
        c.set_enabled("My phone", false);
        let never = |_: &str, _: SocketAddr| unreachable!("an off proxy is not looked for");
        let r = resolve_proxies(&c, &[usb(Some("10.0.0.1"))], &identity(), &never);
        assert!(r.status.is_empty() && r.proxies.is_empty());
        assert!(
            r.excluded.is_empty(),
            "the phone's connection is shared again"
        );
    }

    #[test]
    fn a_fixed_address_is_used_as_it_is() {
        let never = |_: &str, _: SocketAddr| unreachable!("a fixed address is not looked for");
        let r = resolve_proxies(
            &config(&[], Some("192.168.1.5:1080")),
            &[],
            &identity(),
            &never,
        );
        assert!(matches!(find(&r), ProxyFind::Fixed { .. }));
        assert_eq!(r.proxies.len(), 1);
    }

    #[test]
    fn a_fixed_address_on_a_network_goes_over_it_and_waits_for_it() {
        let never = |_: &str, _: SocketAddr| unreachable!("a fixed address is not looked for");
        let c = config(&["Pixel USB"], Some("10.9.9.9:3128"));
        let away = resolve_proxies(&c, &[], &identity(), &never);
        assert!(matches!(find(&away), ProxyFind::NoNetwork));
        assert!(away.proxies.is_empty(), "not tried over another connection");
        let here = resolve_proxies(&c, &[usb(Some("10.0.0.1"))], &identity(), &never);
        assert!(matches!(find(&here), ProxyFind::Fixed { .. }));
        assert_eq!(here.proxies[0].via.as_deref(), Some("usb0"));
        assert!(
            here.excluded.contains("usb0"),
            "the network is kept for its proxy"
        );
    }
}
