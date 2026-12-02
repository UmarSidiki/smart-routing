//! How each phone proxy was found in the service's latest round, for the window's indicator.

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

/// The result of looking for one phone proxy. The service looks every round (about every 5 s)
/// and whenever a network comes or goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ProxyFind {
    /// It has a fixed address, so there is nothing to look for.
    Fixed { addr: SocketAddr },
    /// None of the networks it was set up for is connected.
    NoNetwork,
    /// Its network is connected but has no gateway address yet.
    NoAddress { network: String },
    /// Its network is connected, but nothing answered on the gateway's port.
    NotAnswering { network: String, addr: SocketAddr },
    /// It answered at `addr`, reached over `adapter`.
    Found {
        network: String,
        addr: SocketAddr,
        adapter: String,
    },
}

/// One phone proxy as the service last saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyStatus {
    pub name: String,
    pub find: ProxyFind,
    /// When the service looked, in seconds since 1970.
    pub checked: i64,
}

impl ProxyStatus {
    /// True when the proxy has an address the service can use this round.
    pub fn located(&self) -> bool {
        matches!(self.find, ProxyFind::Fixed { .. } | ProxyFind::Found { .. })
    }

    /// What is happening, in plain words. `None` when it was found: the window shows that as
    /// its own state, and it is not worth a warning.
    pub fn problem(&self) -> Option<String> {
        let name = &self.name;
        match &self.find {
            ProxyFind::Fixed { .. } | ProxyFind::Found { .. } => None,
            ProxyFind::NoNetwork => Some(format!(
                "{name}: connect the phone (USB tethering or its hotspot) to use it."
            )),
            ProxyFind::NoAddress { network } => Some(format!(
                "{name}: {network} has no address yet. Turn the phone's tethering off and on."
            )),
            ProxyFind::NotAnswering { network, addr } => Some(format!(
                "{name}: {network} is connected, but nothing answered at {addr}. Check that the proxy app is running and uses port {}.",
                addr.port()
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(find: ProxyFind) -> ProxyStatus {
        ProxyStatus {
            name: "My phone".into(),
            find,
            checked: 0,
        }
    }

    #[test]
    fn only_problems_are_put_into_words() {
        let addr: SocketAddr = "10.0.0.1:1080".parse().unwrap();
        let found = status(ProxyFind::Found {
            network: "Pixel USB".into(),
            addr,
            adapter: "usb0".into(),
        });
        assert!(found.located());
        assert_eq!(found.problem(), None);
        let silent = status(ProxyFind::NotAnswering {
            network: "Pixel USB".into(),
            addr,
        });
        assert!(!silent.located());
        let text = silent.problem().unwrap();
        assert!(text.contains("nothing answered at 10.0.0.1:1080"), "{text}");
        assert!(text.contains("port 1080"), "{text}");
        assert!(status(ProxyFind::NoNetwork)
            .problem()
            .unwrap()
            .starts_with("My phone: connect"));
    }

    #[test]
    fn the_state_travels_as_tagged_json() {
        let s = status(ProxyFind::NoAddress {
            network: "Hotspot".into(),
        });
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(r#""state":"no_address""#), "{json}");
        assert_eq!(serde_json::from_str::<ProxyStatus>(&json).unwrap(), s);
    }
}
