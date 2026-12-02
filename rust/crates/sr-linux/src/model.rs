use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Interface {
    pub name: String,
    pub state: String,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
    pub gateway: Option<String>,
    pub gateway6: Option<String>,
    pub candidate: bool,
    pub tun: bool,
    /// A Wi-Fi adapter, from sysfs.
    pub wireless: bool,
    /// A phone tether, from its driver and device path (with the name as fallback).
    pub phone: bool,
    /// The USB product name, when the connection is a phone.
    pub product: Option<String>,
}

impl Interface {
    pub fn is_up(&self) -> bool {
        matches!(self.state.as_str(), "UP" | "UNKNOWN")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Uplink {
    pub name: String,
    pub gateway: Option<String>,
    pub gateway6: Option<String>,
    pub weight: u32,
}

/// What route mode does with IPv6.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum V6Policy {
    /// Normal IPv6 routing is left as the network set it.
    #[default]
    Leave,
    /// Every connection has IPv6, so the default route lists each one.
    Balance,
    /// Some connection cannot carry IPv6, so block it and let apps use IPv4.
    Block,
    /// The engine leaves IPv6 routes entirely to the mode manager (VPN mode owns them).
    Unmanaged,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoutePlan {
    pub metric: u32,
    pub uplinks: Vec<Uplink>,
    pub switched_off: Vec<String>,
    pub paused: Vec<String>,
    pub warnings: Vec<String>,
    pub v6: V6Policy,
}

impl Default for RoutePlan {
    fn default() -> Self {
        Self {
            metric: 10,
            uplinks: vec![],
            switched_off: vec![],
            paused: vec![],
            warnings: vec![],
            v6: V6Policy::Leave,
        }
    }
}
