//! What the Proxy page says about each phone proxy. Pure wording, no egui, so it is tested.

use sr_api::{LinkSnapshot, ProxyFind, ProxyStatus};
use sr_core::family::Family;
use sr_core::scheduler::LinkState;

use crate::view::Tone;

/// One phone proxy's state: a tone (none for "off" or "waiting"), a line, and what to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub tone: Option<Tone>,
    pub text: String,
    pub hint: Option<String>,
}

fn line(tone: Option<Tone>, text: impl Into<String>, hint: Option<&str>) -> Line {
    Line {
        tone,
        text: text.into(),
        hint: hint.map(Into::into),
    }
}

/// `status` is the service's latest look for the proxy, `slot` its connection in the snapshot,
/// and `network` turns a network key into the name the person knows.
pub fn status_line(
    enabled: bool,
    status: Option<&ProxyStatus>,
    slot: Option<&LinkSnapshot>,
    network: &dyn Fn(&str) -> String,
) -> Line {
    if !enabled {
        return line(
            None,
            "Off. It is not looked for, and its connection is used directly.",
            None,
        );
    }
    let Some(status) = status else {
        return line(None, "Not looked for yet.", None);
    };
    let internet = slot.map(|s| s.state[Family::V4.idx()]);
    match &status.find {
        ProxyFind::NoNetwork => line(
            None,
            "Waiting for its connection.",
            Some("Connect the phone with USB tethering or join its hotspot (or the network)."),
        ),
        ProxyFind::NoAddress { network: n } => line(
            Some(Tone::Warn),
            format!("{} is connected but has no address yet.", network(n)),
            Some("Turn the phone's tethering off and on again."),
        ),
        ProxyFind::NotAnswering { network: n, addr } => line(
            Some(Tone::Bad),
            format!(
                "{} is connected, but no proxy answers on port {}.",
                network(n),
                addr.port()
            ),
            Some("Start the proxy (the proxy app on the phone) and check the port."),
        ),
        ProxyFind::Found {
            network: n, addr, ..
        } => match internet {
            Some(LinkState::Up) => line(
                Some(Tone::Good),
                format!("Working, at {} on {}", addr.ip(), network(n)),
                None,
            ),
            Some(LinkState::Down) => line(
                Some(Tone::Bad),
                format!(
                    "Found on {}, but it does not reach the internet.",
                    network(n)
                ),
                Some("Check that the phone has mobile data, or that its VPN is connected. It is tried again shortly."),
            ),
            _ => line(
                Some(Tone::Warn),
                format!("Found on {}. Checking its internet…", network(n)),
                None,
            ),
        },
        ProxyFind::Fixed { addr } => match internet {
            Some(LinkState::Up) => line(Some(Tone::Good), format!("Working, at {addr}"), None),
            Some(LinkState::Down) => line(
                Some(Tone::Bad),
                format!("No internet through {addr}."),
                Some("Check that the proxy is running and can reach the internet."),
            ),
            _ => line(Some(Tone::Warn), format!("Checking {addr}…"), None),
        },
    }
}

/// How the proxy is found, for the auto-detect indicator: the networks it is looked for on, or
/// its fixed address.
pub fn finding(fixed: Option<std::net::SocketAddr>, networks: &[String]) -> String {
    match fixed {
        Some(addr) => format!("Fixed address {addr}"),
        None if networks.is_empty() => "No network chosen".into(),
        None => format!("Auto-detect on {}", networks.join(" or ")),
    }
}

/// "just now", "12 s ago", "3 min ago".
pub fn ago(seconds: i64) -> String {
    match seconds {
        s if s < 3 => "just now".into(),
        s if s < 60 => format!("{s} s ago"),
        s => format!("{} min ago", s / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(state: LinkState) -> LinkSnapshot {
        LinkSnapshot {
            name: "My phone".into(),
            display_name: None,
            network: None,
            color: None,
            product: None,
            wireless: false,
            state: [state; 2],
            weight: [1.0; 2],
            peak: [0.0; 2],
            present: true,
            usable: true,
            active: 0,
            total: 0,
            failed: 0,
            bytes_in: 0,
            bytes_out: 0,
            rate_in: 0.0,
            rate_out: 0.0,
            limit_mbit: 0.0,
            phone: true,
            cooling: false,
            allowance: None,
        }
    }

    fn status(find: ProxyFind) -> ProxyStatus {
        ProxyStatus {
            name: "My phone".into(),
            find,
            checked: 0,
        }
    }

    fn names(key: &str) -> String {
        if key == "usb:123" {
            "Pixel USB".into()
        } else {
            key.into()
        }
    }

    #[test]
    fn found_and_working_names_the_network_as_the_person_knows_it() {
        let s = status(ProxyFind::Found {
            network: "usb:123".into(),
            addr: "10.0.0.1:1080".parse().unwrap(),
            adapter: "usb0".into(),
        });
        let l = status_line(true, Some(&s), Some(&slot(LinkState::Up)), &names);
        assert_eq!(l.tone, Some(Tone::Good));
        assert_eq!(l.text, "Working, at 10.0.0.1 on Pixel USB");
        let down = status_line(true, Some(&s), Some(&slot(LinkState::Down)), &names);
        assert_eq!(down.tone, Some(Tone::Bad));
        assert!(down.hint.unwrap().contains("mobile data"));
    }

    #[test]
    fn a_silent_proxy_app_says_what_to_do() {
        let s = status(ProxyFind::NotAnswering {
            network: "usb:123".into(),
            addr: "10.0.0.1:8080".parse().unwrap(),
        });
        let l = status_line(true, Some(&s), None, &names);
        assert_eq!(l.tone, Some(Tone::Bad));
        assert_eq!(
            l.text,
            "Pixel USB is connected, but no proxy answers on port 8080."
        );
        assert!(l.hint.is_some());
    }

    #[test]
    fn off_and_waiting_are_not_problems() {
        let away = status(ProxyFind::NoNetwork);
        assert_eq!(status_line(false, Some(&away), None, &names).tone, None);
        assert_eq!(status_line(true, Some(&away), None, &names).tone, None);
    }

    #[test]
    fn the_indicator_says_how_the_proxy_is_found() {
        assert_eq!(
            finding(None, &["Pixel USB".into(), "Hotspot".into()]),
            "Auto-detect on Pixel USB or Hotspot"
        );
        assert_eq!(
            finding(Some("10.0.0.1:1080".parse().unwrap()), &[]),
            "Fixed address 10.0.0.1:1080"
        );
        assert_eq!(ago(1), "just now");
        assert_eq!(ago(12), "12 s ago");
        assert_eq!(ago(180), "3 min ago");
    }
}
