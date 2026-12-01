use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Interface {
    pub name: String,
    pub state: String,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
    pub gateway: Option<String>,
    pub candidate: bool,
    pub tun: bool,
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
    pub weight: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoutePlan {
    pub metric: u32,
    pub uplinks: Vec<Uplink>,
    pub switched_off: Vec<String>,
    pub paused: Vec<String>,
    pub warnings: Vec<String>,
}

impl Default for RoutePlan {
    fn default() -> Self {
        Self {
            metric: 10,
            uplinks: vec![],
            switched_off: vec![],
            paused: vec![],
            warnings: vec![],
        }
    }
}
