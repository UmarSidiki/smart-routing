//! App rules as the engine uses them: each connection key (a network or an adapter) turned into
//! the adapter or phone proxy names the scheduler knows. Done once per round, so a new flow only
//! has to find its app.

use sr_config::{AppRule, ProxyConfig};
use sr_linux::identity::Identity;
use sr_linux::model::Interface;
use sr_vpn::AppChoice;

/// The names a connection key stands for right now. A key that matches nothing today is kept as
/// it is: it matches no link, so the app waits for its connection (or its backup) instead of
/// quietly using every connection.
fn names_for(
    key: &str,
    identity: &Identity,
    interfaces: &[Interface],
    proxies: &[ProxyConfig],
) -> Vec<String> {
    let mut out: Vec<String> = interfaces
        .iter()
        .filter(|i| i.name == key || identity.key(&i.name).as_deref() == Some(key))
        .map(|i| i.name.clone())
        .chain(
            proxies
                .iter()
                .filter(|p| p.name == key)
                .map(|p| p.name.clone()),
        )
        .collect();
    if out.is_empty() {
        out.push(key.to_owned());
    }
    out
}

pub fn resolve(
    rules: &[AppRule],
    identity: &Identity,
    interfaces: &[Interface],
    proxies: &[ProxyConfig],
) -> Vec<AppChoice> {
    rules
        .iter()
        .filter(|r| !r.id.is_empty())
        .map(|r| AppChoice {
            id: r.id.clone(),
            exe: r.exe.clone(),
            name: r.id.clone(),
            allowed: r
                .connections
                .iter()
                .flat_map(|k| names_for(k, identity, interfaces, proxies))
                .collect(),
            backup: r.backup.as_deref().and_then(|k| {
                names_for(k, identity, interfaces, proxies)
                    .into_iter()
                    .next()
            }),
            limit_mbit: r.limit_mbit,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn iface(name: &str) -> Interface {
        Interface {
            name: name.into(),
            ..Interface::default()
        }
    }

    fn rule(id: &str, connections: &[&str], backup: Option<&str>) -> AppRule {
        AppRule {
            id: id.into(),
            exe: None,
            connections: connections.iter().map(|s| (*s).to_owned()).collect(),
            backup: backup.map(Into::into),
            limit_mbit: 0.0,
        }
    }

    #[test]
    fn network_keys_become_adapter_names_and_proxies_keep_theirs() {
        let identity = Identity {
            networks: HashMap::from([("wlan0".to_owned(), "Home-5G".to_owned())]),
            ..Identity::default()
        };
        let ifaces = [iface("wlan0"), iface("eth0")];
        let proxy = ProxyConfig {
            name: "Phone".into(),
            kind: sr_config::ProxyKind::Socks5,
            networks: vec![],
            port: 1080,
            addr: None,
            user: None,
            pass: None,
            via: None,
        };
        let got = resolve(
            &[rule("firefox", &["Home-5G", "Phone"], Some("eth0"))],
            &identity,
            &ifaces,
            &[proxy],
        );
        assert_eq!(got[0].allowed, ["wlan0", "Phone"]);
        assert_eq!(got[0].backup.as_deref(), Some("eth0"));
    }

    #[test]
    fn an_offline_connection_never_widens_the_rule_to_every_connection() {
        let got = resolve(
            &[rule("steam", &["usb:ABC"], None)],
            &Identity::default(),
            &[iface("wlan0")],
            &[],
        );
        assert_eq!(
            got[0].allowed,
            ["usb:ABC"],
            "kept, so nothing matches it today"
        );
    }

    #[test]
    fn a_rule_without_connections_allows_every_connection() {
        let got = resolve(&[rule("curl", &[], None)], &Identity::default(), &[], &[]);
        assert!(got[0].allowed.is_empty());
    }
}
