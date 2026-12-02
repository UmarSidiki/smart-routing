//! Pure presentation logic: wording and number formatting. No egui here, so it is unit tested.

use std::collections::HashSet;

use sr_api::{LinkSnapshot, Snapshot};
use sr_core::family::Family;
use sr_core::scheduler::LinkState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headline {
    pub tone: Tone,
    pub title: String,
    pub detail: String,
}

/// Connections that carry traffic now: present, in use and with internet.
pub fn working(stats: &[LinkSnapshot]) -> Vec<&LinkSnapshot> {
    stats
        .iter()
        .filter(|s| s.present && s.usable && s.state[Family::V4.idx()] == LinkState::Up)
        .collect()
}

/// A connection's name as the person gave it, else the adapter or proxy name.
pub fn label(s: &LinkSnapshot) -> String {
    s.display_name.clone().unwrap_or_else(|| s.name.clone())
}

/// The one-sentence answer shown at the top of Home.
pub fn headline(stats: &[LinkSnapshot], error: Option<&str>, online: bool) -> Headline {
    let say = |tone, title: &str, detail: &str| Headline {
        tone,
        title: title.into(),
        detail: detail.into(),
    };
    if let Some(e) = error {
        return Headline {
            tone: Tone::Bad,
            title: "Cannot read your connections".into(),
            detail: e.into(),
        };
    }
    let present: Vec<_> = stats.iter().filter(|s| s.present).collect();
    if present.is_empty() {
        return say(
            Tone::Bad,
            "No connections found",
            "Plug in Ethernet, join a Wi-Fi network or connect a phone.",
        );
    }
    let up = working(stats);
    match up.len() {
        0 => say(
            Tone::Bad,
            "No connection has internet",
            "Smart Routing keeps checking and will use a connection as soon as it works.",
        ),
        // One connection is a working setup (a phone proxy on its own, for one), not a problem.
        1 => say(
            Tone::Good,
            &format!("Working: using {}", label(up[0])),
            "Everything goes through this one connection. Add another (Wi-Fi, a phone, a cable) to share the load.",
        ),
        n if !online => say(
            Tone::Warn,
            &format!("{n} connections ready, sharing is off"),
            "Turn Sharing on to use them together.",
        ),
        n => Headline {
            tone: Tone::Good,
            title: format!("Working: sharing {n} connections"),
            detail:
                "New connections are spread across them, and one dropping out does not stop you."
                    .into(),
        },
    }
}

/// The real adapters a speed test can bind to: every connected one, including those left out of
/// sharing or kept for a phone proxy (they still reach the internet). Only a link the probes
/// have found offline is skipped. Phone proxies are not adapters; `speed_view` adds them.
pub fn speedtest_names(snapshot: &Snapshot) -> Vec<String> {
    let offline: HashSet<&str> = snapshot
        .stats
        .iter()
        .filter(|s| s.present && s.state[Family::V4.idx()] == LinkState::Down)
        .map(|s| s.name.as_str())
        .collect();
    snapshot
        .interfaces
        .iter()
        .filter(|i| i.candidate && i.is_up() && !i.ipv4.is_empty())
        .filter(|i| !offline.contains(i.name.as_str()))
        .map(|i| i.name.clone())
        .collect()
}

pub fn status_text(state: LinkState, paused: bool, off: bool) -> &'static str {
    match (off, paused, state) {
        (true, _, _) => "Off",
        (_, true, _) => "Paused: no internet",
        (_, _, LinkState::Up) => "Online",
        (_, _, LinkState::Down) => "No internet",
        (_, _, LinkState::Unknown) => "Checking…",
    }
}

pub fn status_tone(state: LinkState, paused: bool, off: bool) -> Option<Tone> {
    match (off, paused, state) {
        (true, _, _) => None,
        (_, true, _) | (_, _, LinkState::Down) => Some(Tone::Bad),
        (_, _, LinkState::Up) => Some(Tone::Good),
        (_, _, LinkState::Unknown) => Some(Tone::Warn),
    }
}

/// Bytes per second shown as megabits per second, the unit people know from speed tests.
pub fn mbit(bytes_per_sec: f64) -> f64 {
    bytes_per_sec * 8.0 / 1_000_000.0
}

pub fn fmt_rate(bytes_per_sec: f64) -> String {
    let m = mbit(bytes_per_sec);
    if m >= 100.0 {
        format!("{m:.0} Mbit/s")
    } else if m >= 1.0 {
        format!("{m:.1} Mbit/s")
    } else {
        format!("{:.0} kbit/s", m * 1000.0)
    }
}

pub fn fmt_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(name: &str, state: LinkState) -> LinkSnapshot {
        LinkSnapshot::from(&sr_core::scheduler::SlotStats {
            name: name.into(),
            state: [state, LinkState::Unknown],
            weight: [1.0, 1.0],
            peak: [0.0, 0.0],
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
            phone: false,
            cooling: false,
        })
    }

    #[test]
    fn headline_tells_the_state_in_plain_words() {
        assert_eq!(headline(&[], None, true).tone, Tone::Bad);
        let one = [stat("a", LinkState::Up), stat("b", LinkState::Down)];
        let h = headline(&one, None, true);
        assert_eq!(
            h.tone,
            Tone::Good,
            "one working connection is not a problem"
        );
        assert!(h.title.starts_with("Working: using "), "{}", h.title);
        let two = [stat("a", LinkState::Up), stat("b", LinkState::Up)];
        let h = headline(&two, None, true);
        assert_eq!(
            (h.tone, h.title.as_str()),
            (Tone::Good, "Working: sharing 2 connections")
        );
        assert_eq!(
            headline(&two, None, false).title,
            "2 connections ready, sharing is off"
        );
        assert_eq!(headline(&two, Some("boom"), true).detail, "boom");
        let none = [stat("a", LinkState::Down)];
        assert_eq!(
            headline(&none, None, true).title,
            "No connection has internet"
        );
    }

    #[test]
    fn status_wording_and_tone_agree() {
        assert_eq!(status_text(LinkState::Up, false, true), "Off");
        assert_eq!(status_tone(LinkState::Up, false, true), None);
        assert_eq!(
            status_text(LinkState::Up, true, false),
            "Paused: no internet"
        );
        assert_eq!(status_tone(LinkState::Up, false, false), Some(Tone::Good));
    }

    #[test]
    fn a_speed_test_uses_real_adapters_only() {
        use sr_core::scheduler::SlotStats;
        use sr_linux::model::Interface;

        let iface = |name: &str, up: bool| Interface {
            name: name.into(),
            state: if up { "UP" } else { "DOWN" }.into(),
            ipv4: vec!["10.0.0.2".into()],
            candidate: true,
            ..Interface::default()
        };
        let mut interfaces = vec![
            iface("wlan0", true),
            iface("usb0", true),
            iface("eno1", false),
            iface("lo", true),
        ];
        interfaces[3].candidate = false;
        let snap = Snapshot {
            interfaces,
            stats: vec![
                stat("wlan0", LinkState::Up),
                stat("usb0", LinkState::Down),
                LinkSnapshot::from(&SlotStats {
                    name: "Phone USB".into(),
                    state: [LinkState::Up; 2],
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
                }),
            ],
            ..Snapshot::default()
        };
        assert_eq!(speedtest_names(&snap), ["wlan0"]);
    }

    #[test]
    fn a_connection_kept_for_a_phone_proxy_is_still_measured() {
        let mut kept = stat("usb0", LinkState::Unknown);
        kept.usable = false;
        let snap = Snapshot {
            interfaces: vec![sr_linux::model::Interface {
                name: "usb0".into(),
                state: "UP".into(),
                ipv4: vec!["10.0.0.2".into()],
                candidate: true,
                ..sr_linux::model::Interface::default()
            }],
            stats: vec![kept],
            ..Snapshot::default()
        };
        assert_eq!(speedtest_names(&snap), ["usb0"]);
    }

    #[test]
    fn numbers_are_readable() {
        assert_eq!(fmt_rate(125_000.0), "1.0 Mbit/s");
        assert_eq!(fmt_rate(12_500.0), "100 kbit/s");
        assert_eq!(fmt_rate(25_000_000.0), "200 Mbit/s");
        assert_eq!(fmt_bytes(999), "999 B");
        assert_eq!(fmt_bytes(1_500_000), "1.5 MB");
        assert_eq!(fmt_bytes(3_200_000_000), "3.2 GB");
    }
}
