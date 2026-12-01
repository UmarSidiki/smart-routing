//! Pure presentation logic: wording and number formatting. No egui here, so it is unit tested.

use sr_core::family::Family;
use sr_core::scheduler::{LinkState, SlotStats};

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

/// The one-sentence answer shown at the top of Home.
pub fn headline(stats: &[SlotStats], error: Option<&str>) -> Headline {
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
    let up = present
        .iter()
        .filter(|s| s.state[Family::V4.idx()] == LinkState::Up)
        .count();
    match up {
        0 => say(
            Tone::Bad,
            "No connection has internet",
            "Smart Routing keeps checking and will use a connection as soon as it works.",
        ),
        1 => say(
            Tone::Warn,
            "Using 1 connection",
            "Add a second connection (Wi-Fi, a phone, another cable) to share the load.",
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

/// The file name a download URL points at, for a default "save as".
pub fn file_name_from_url(url: &str) -> String {
    url.split(['?', '#'])
        .next()
        .and_then(|u| u.rsplit('/').next())
        .filter(|n| !n.is_empty() && !n.contains(':'))
        .unwrap_or("download.bin")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(name: &str, state: LinkState) -> SlotStats {
        SlotStats {
            name: name.into(),
            state: [state, LinkState::Unknown],
            weight: [1.0, 1.0],
            peak: [0.0, 0.0],
            present: true,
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
        }
    }

    #[test]
    fn headline_tells_the_state_in_plain_words() {
        assert_eq!(headline(&[], None).tone, Tone::Bad);
        let one = [stat("a", LinkState::Up), stat("b", LinkState::Down)];
        assert_eq!(headline(&one, None).title, "Using 1 connection");
        let two = [stat("a", LinkState::Up), stat("b", LinkState::Up)];
        let h = headline(&two, None);
        assert_eq!(
            (h.tone, h.title.as_str()),
            (Tone::Good, "Working: sharing 2 connections")
        );
        assert_eq!(headline(&two, Some("boom")).detail, "boom");
        let none = [stat("a", LinkState::Down)];
        assert_eq!(headline(&none, None).title, "No connection has internet");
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
    fn numbers_are_readable() {
        assert_eq!(fmt_rate(125_000.0), "1.0 Mbit/s");
        assert_eq!(fmt_rate(12_500.0), "100 kbit/s");
        assert_eq!(fmt_rate(25_000_000.0), "200 Mbit/s");
        assert_eq!(fmt_bytes(999), "999 B");
        assert_eq!(fmt_bytes(1_500_000), "1.5 MB");
        assert_eq!(fmt_bytes(3_200_000_000), "3.2 GB");
    }

    #[test]
    fn file_names_come_from_the_url() {
        assert_eq!(file_name_from_url("https://x.org/a/b.iso?token=1"), "b.iso");
        assert_eq!(file_name_from_url("https://x.org/"), "download.bin");
    }
}
