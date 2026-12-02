//! VPN mode: a virtual adapter (`sr0`) that every app uses, with no outside server. The engine
//! ends each app connection on this computer and re-dials it over the connection the scheduler
//! picks, so one connection still uses one link. Linux only for now; other platforms keep the
//! local proxy.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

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
    pub name: String,
    /// Adapter or proxy names; empty means every connection.
    pub allowed: Vec<String>,
    pub backup: Option<String>,
    pub limit_mbit: f64,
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
    /// The OS index of an adapter, needed to pin UDP sockets to a link.
    #[allow(clippy::type_complexity)]
    pub index_of: Arc<dyn Fn(&str) -> Option<u32> + Send + Sync>,
    /// Which app owns a flow, and what its rule allows.
    #[allow(clippy::type_complexity)]
    pub rule_for: Arc<dyn Fn(u16, SocketAddr) -> Option<AppChoice> + Send + Sync>,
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
    fn cleanup_removes_routes_and_the_adapter() {
        let cmds: Vec<String> = cleanup_commands().iter().map(|c| c.join(" ")).collect();
        assert!(cmds.contains(&"route del 0.0.0.0/1".to_owned()));
        assert!(cmds.contains(&"-6 route del ::/1".to_owned()));
        assert!(cmds.contains(&"link del sr0".to_owned()));
    }
}
