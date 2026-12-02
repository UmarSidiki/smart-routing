//! What a speed test measures. Pure, no egui, so it is tested.

use sr_api::{ProxyFind, Snapshot};
use sr_config::{Config, ProxyKind};
use sr_core::family::Family;
use sr_core::scheduler::LinkState;
use sr_dl::fetch::{proxy_url, Route};

/// One connection to measure, by the name the snapshot knows it under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub route: Route,
}

/// Every connected adapter, then every phone proxy the service found, reached the way the
/// service reaches it (over the phone's own adapter). A found proxy is measured in place of its
/// phone's adapter, since both are the same mobile data; a proxy that is not found leaves the
/// adapter in, so the phone is still measured. Also returns, in words, the proxies that cannot be
/// tested from the window.
pub fn targets(snapshot: &Snapshot, config: &Config) -> (Vec<Target>, Vec<String>) {
    let mut out: Vec<Target> = crate::view::speedtest_names(snapshot)
        .into_iter()
        .map(|name| Target {
            route: Route::adapter(name.clone()),
            name,
        })
        .collect();
    let mut skipped = Vec::new();
    let mut replaced = Vec::new();
    for status in &snapshot.proxies {
        let Some(proxy) = config.proxies.iter().find(|p| p.name == status.name) else {
            continue;
        };
        if !config.enabled_for(None, &proxy.name) {
            continue;
        }
        let down = snapshot.stats.iter().any(|s| {
            s.name == proxy.name && s.present && s.state[Family::V4.idx()] == LinkState::Down
        });
        let (addr, interface) = match &status.find {
            ProxyFind::Found { addr, adapter, .. } => (*addr, Some(adapter.clone())),
            ProxyFind::Fixed { addr } => (*addr, None),
            _ => continue,
        };
        if down {
            continue;
        }
        let login = match (&proxy.user, &proxy.pass) {
            (Some(user), Some(pass)) => Some((user.as_str(), pass.as_str())),
            (Some(_), None) => {
                skipped.push(format!(
                    "{}: its password is kept by the background service, so it is not tested here.",
                    proxy.name
                ));
                continue;
            }
            (None, _) => None,
        };
        if let Some(adapter) = &interface {
            replaced.push(adapter.clone());
        }
        out.push(Target {
            name: proxy.name.clone(),
            route: Route {
                interface,
                proxy: Some(proxy_url(proxy.kind == ProxyKind::Socks5, addr, login)),
            },
        });
    }
    out.retain(|t| t.route.proxy.is_some() || !replaced.contains(&t.name));
    (out, skipped)
}

#[cfg(test)]
mod tests {
    use sr_api::{LinkSnapshot, ProxyStatus};
    use sr_config::ProxyConfig;
    use sr_linux::model::Interface;

    use super::*;

    fn proxy(name: &str, user: Option<&str>, pass: Option<&str>) -> ProxyConfig {
        ProxyConfig {
            name: name.into(),
            kind: ProxyKind::Socks5,
            networks: vec!["Pixel USB".into()],
            port: 1080,
            addr: None,
            user: user.map(Into::into),
            pass: pass.map(Into::into),
            via: None,
        }
    }

    fn found(name: &str) -> ProxyStatus {
        ProxyStatus {
            name: name.into(),
            find: ProxyFind::Found {
                network: "Pixel USB".into(),
                addr: "10.0.0.1:1080".parse().unwrap(),
                adapter: "usb0".into(),
            },
            checked: 0,
        }
    }

    fn snapshot(proxies: Vec<ProxyStatus>) -> Snapshot {
        Snapshot {
            interfaces: ["wlan0", "usb0"]
                .map(|name| Interface {
                    name: name.into(),
                    state: "UP".into(),
                    ipv4: vec!["192.168.1.2".into()],
                    candidate: true,
                    ..Interface::default()
                })
                .into(),
            stats: Vec::<LinkSnapshot>::new(),
            proxies,
            ..Snapshot::default()
        }
    }

    #[test]
    fn a_found_phone_proxy_is_tested_over_the_phones_adapter() {
        let config = Config {
            proxies: vec![proxy("My phone", None, None)],
            ..Config::default()
        };
        let (t, skipped) = targets(&snapshot(vec![found("My phone")]), &config);
        assert!(skipped.is_empty());
        assert_eq!(t.len(), 2, "the proxy replaces the phone's adapter: {t:?}");
        assert_eq!(t[0].route, Route::adapter("wlan0"));
        assert_eq!(t[1].name, "My phone");
        assert_eq!(t[1].route.interface.as_deref(), Some("usb0"));
        assert_eq!(t[1].route.proxy.as_deref(), Some("socks5h://10.0.0.1:1080"));
    }

    #[test]
    fn proxies_not_found_off_or_without_a_known_password_are_left_out() {
        let mut config = Config {
            proxies: vec![
                proxy("Away", None, None),
                proxy("Off", None, None),
                proxy("Locked", Some("me"), None),
            ],
            ..Config::default()
        };
        config.set_enabled("Off", false);
        let away = ProxyStatus {
            find: ProxyFind::NoNetwork,
            ..found("Away")
        };
        let (t, skipped) = targets(
            &snapshot(vec![away, found("Off"), found("Locked")]),
            &config,
        );
        let names: Vec<&str> = t.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["wlan0", "usb0"], "the phone is measured directly");
        assert_eq!(skipped.len(), 1);
        assert!(skipped[0].starts_with("Locked: its password"));
    }
}
