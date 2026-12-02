//! VPN mode: a virtual adapter (`sr0`) that every app uses, with no outside server. The engine
//! ends each app connection on this computer and re-dials it over the connection the scheduler
//! picks, so one connection still uses one link. Linux only for now; other platforms keep the
//! local proxy.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, RwLock};

use sr_core::scheduler::Scheduler;
use sr_proxy::dial::Dialer;

pub const ADAPTER: &str = "sr0";
/// Route mode's adapter for a phone proxy.
pub const PHONE_ADAPTER: &str = "srp0";

/// 198.18.0.0/15 is reserved for benchmarks, so it can never clash with a real site.
pub const ADDRESS4: &str = "198.18.0.1";
pub const ADDRESS6: &str = "fd73:726f:7574::1";
pub const PHONE_ADDRESS4: &str = "198.19.0.1";
pub const PHONE_ADDRESS6: &str = "fd73:726f:7575::1";
pub const MTU: u16 = 9000;

/// The app behind a flow and the connections its rule allows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppChoice {
    pub id: String,
    /// The program's file name, when the rule knows it.
    pub exe: Option<String>,
    pub name: String,
    /// Adapter or proxy names; empty means every connection.
    pub allowed: Vec<String>,
    pub backup: Option<String>,
    pub limit_mbit: f64,
}

/// App rules with their connections already turned into adapter or proxy names. The service
/// refreshes it every round. While it is empty no flow needs its app looked up, which is the
/// common case and costs nothing.
pub type AppRules = Arc<RwLock<Vec<AppChoice>>>;

/// The app behind a flow as the system names it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// The desktop app id from its systemd scope, or the executable's path.
    pub id: String,
    /// A name people know (from the app's `.desktop` file), else the executable's name.
    pub name: String,
    /// The executable's file name.
    pub exe: String,
}

/// The app behind a flow: `(udp, the app's local port, the remote)`. It reads `/proc`, so the
/// engine calls it off its async threads, and only when a rule exists.
pub type Identify = Arc<dyn Fn(bool, u16, SocketAddr) -> Option<Seen> + Send + Sync>;

/// The rule that applies to an app. A rule's id may be the app id (what the installed-apps list
/// stores), its display name or its executable name: a program started from a terminal runs in
/// the terminal's scope, so only its executable name identifies it.
pub fn choose(rules: &[AppChoice], seen: &Seen) -> Option<AppChoice> {
    rules
        .iter()
        .find(|r| {
            r.id == seen.id
                || r.id.eq_ignore_ascii_case(&seen.name)
                || r.id.eq_ignore_ascii_case(&seen.exe)
                || r.exe
                    .as_deref()
                    .is_some_and(|e| !seen.exe.is_empty() && e.eq_ignore_ascii_case(&seen.exe))
        })
        .map(|r| AppChoice {
            name: seen.name.clone(),
            ..r.clone()
        })
}

pub struct Options {
    pub adapter: String,
    pub address4: Ipv4Addr,
    pub address6: Ipv6Addr,
    /// Install `/1` routes and pause them when only one connection works (VPN mode).
    pub add_routes: bool,
    /// Send every flow over this slot. Used by route mode's phone adapter; `None` uses the scheduler.
    pub forced_link: Option<String>,
    pub scheduler: Arc<std::sync::Mutex<Scheduler>>,
    pub dialer: Arc<dyn Dialer>,
    /// The OS index of an adapter, needed to pin UDP and ping sockets to a link. `None` for a
    /// proxy slot, which has no adapter of its own.
    #[allow(clippy::type_complexity)]
    pub index_of: Arc<dyn Fn(&str) -> Option<u32> + Send + Sync>,
    pub apps: AppRules,
    pub identify: Identify,
    pub log: Arc<dyn Fn(&str) + Send + Sync>,
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{start, Handle};

#[cfg(not(target_os = "linux"))]
pub struct Handle;

#[cfg(not(target_os = "linux"))]
impl Handle {
    pub fn stop(&mut self) {}
}

#[cfg(not(target_os = "linux"))]
pub fn start(_: Options) -> Result<Handle, String> {
    Err("VPN mode runs on Linux only; use the local proxy here.".into())
}

/// The routes that send every app through the adapter. `/1` halves beat the default route
/// without replacing it, so removing them restores normal routing by itself.
pub fn route_commands_for(adapter: &str, with_ipv6: bool) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for net in ["0.0.0.0/1", "128.0.0.0/1"] {
        out.push(vec![
            "route".into(),
            "replace".into(),
            net.into(),
            "dev".into(),
            adapter.into(),
        ]);
    }
    if with_ipv6 {
        for net in ["::/1", "8000::/1"] {
            out.push(vec![
                "-6".into(),
                "route".into(),
                "replace".into(),
                net.into(),
                "dev".into(),
                adapter.into(),
            ]);
        }
    }
    out
}

pub fn route_commands(with_ipv6: bool) -> Vec<Vec<String>> {
    route_commands_for(ADAPTER, with_ipv6)
}

pub fn cleanup_commands_for(adapter: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for net in ["0.0.0.0/1", "128.0.0.0/1"] {
        out.push(vec!["route".into(), "del".into(), net.into()]);
    }
    for net in ["::/1", "8000::/1"] {
        out.push(vec!["-6".into(), "route".into(), "del".into(), net.into()]);
    }
    out.push(vec!["link".into(), "del".into(), adapter.into()]);
    out
}

pub fn cleanup_commands() -> Vec<Vec<String>> {
    cleanup_commands_for(ADAPTER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_use_the_adapter_and_are_half_defaults() {
        let cmds: Vec<String> = route_commands(true).iter().map(|c| c.join(" ")).collect();
        assert!(cmds.contains(&"route replace 0.0.0.0/1 dev sr0".to_owned()));
        assert!(cmds.contains(&"route replace 128.0.0.0/1 dev sr0".to_owned()));
        assert!(cmds.contains(&"-6 route replace ::/1 dev sr0".to_owned()));
        assert!(cmds.contains(&"-6 route replace 8000::/1 dev sr0".to_owned()));
        assert!(!route_commands(false)
            .iter()
            .any(|c| c.iter().any(|a| a == "-6")));
    }

    #[test]
    fn a_rule_matches_by_id_or_display_name_and_keeps_the_name_seen() {
        let rules = vec![AppChoice {
            id: "firefox".into(),
            exe: None,
            name: "firefox".into(),
            allowed: vec!["wlan0".into()],
            backup: Some("usb0".into()),
            limit_mbit: 5.0,
        }];
        let seen = |id: &str, name: &str, exe: &str| Seen {
            id: id.into(),
            name: name.into(),
            exe: exe.into(),
        };
        let by_id = choose(
            &rules,
            &seen("firefox", "Firefox Web Browser", "firefox-bin"),
        )
        .unwrap();
        assert_eq!(by_id.name, "Firefox Web Browser");
        assert_eq!(by_id.allowed, ["wlan0"]);
        assert!(choose(&rules, &seen("org.mozilla.firefox", "Firefox", "firefox")).is_some());
        assert!(
            choose(&rules, &seen("org.kde.konsole", "Konsole", "firefox")).is_some(),
            "started from a terminal, found by its executable"
        );
        assert!(choose(&rules, &seen("steam", "Steam", "steam")).is_none());
    }

    #[test]
    fn cleanup_removes_routes_and_the_adapter() {
        let cmds: Vec<String> = cleanup_commands().iter().map(|c| c.join(" ")).collect();
        assert!(cmds.contains(&"route del 0.0.0.0/1".to_owned()));
        assert!(cmds.contains(&"-6 route del ::/1".to_owned()));
        assert!(cmds.contains(&"link del sr0".to_owned()));
    }
}
