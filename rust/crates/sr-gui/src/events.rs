//! What happened, in words: derived by comparing consecutive snapshots.

use std::collections::{HashMap, VecDeque};

use sr_api::LinkSnapshot;
use sr_core::family::Family;
use sr_core::scheduler::LinkState;

const KEEP: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Info,
    Good,
    Warn,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub at: String,
    pub kind: Kind,
    pub text: String,
}

#[derive(Default)]
pub struct Feed {
    last: HashMap<String, (LinkState, bool)>,
    pub events: VecDeque<Event>,
}

impl Feed {
    /// Compare with the previous round; returns the events that are new.
    /// The first round only records a baseline.
    pub fn observe(&mut self, at: &str, stats: &[LinkSnapshot]) -> Vec<Event> {
        let first = self.last.is_empty();
        let mut fresh = Vec::new();
        let mut now = HashMap::new();
        for s in stats.iter().filter(|s| s.present) {
            let state = s.state[Family::V4.idx()];
            if let Some(&(prev, prev_cooling)) = self.last.get(&s.name) {
                fresh.extend(change(&s.name, prev, state, prev_cooling, s.cooling));
            } else if !first {
                fresh.push(new(Kind::Info, format!("{} appeared", s.name)));
            }
            now.insert(s.name.clone(), (state, s.cooling));
        }
        if !first {
            for gone in self.last.keys().filter(|n| !now.contains_key(*n)) {
                fresh.push(new(Kind::Warn, format!("{gone} disappeared")));
            }
        }
        self.last = now;
        for e in &mut fresh {
            e.at = at.to_owned();
            if self.events.len() == KEEP {
                self.events.pop_front();
            }
            self.events.push_back(e.clone());
        }
        fresh
    }
}

fn new(kind: Kind, text: String) -> Event {
    Event {
        at: String::new(),
        kind,
        text,
    }
}

fn change(
    name: &str,
    prev: LinkState,
    now: LinkState,
    was_cooling: bool,
    cooling: bool,
) -> Vec<Event> {
    let mut out = Vec::new();
    if prev != now {
        out.push(match now {
            LinkState::Up => new(Kind::Good, format!("{name} is back online")),
            LinkState::Down => new(Kind::Bad, format!("{name} lost its connection")),
            _ => new(Kind::Warn, format!("{name} is unstable")),
        });
    }
    if cooling != was_cooling {
        out.push(if cooling {
            new(Kind::Warn, format!("{name} is resting to cool down"))
        } else {
            new(Kind::Good, format!("{name} finished cooling down"))
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(name: &str, state: LinkState, cooling: bool) -> LinkSnapshot {
        LinkSnapshot::from(&sr_core::scheduler::SlotStats {
            name: name.into(),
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
            phone: false,
            cooling,
        })
    }

    #[test]
    fn the_first_round_is_a_silent_baseline() {
        let mut f = Feed::default();
        assert!(f
            .observe("t", &[stat("wlan0", LinkState::Up, false)])
            .is_empty());
    }

    #[test]
    fn drops_returns_and_cooling_are_reported_once() {
        let mut f = Feed::default();
        f.observe("1", &[stat("wlan0", LinkState::Up, false)]);
        let e = f.observe("2", &[stat("wlan0", LinkState::Down, false)]);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].kind, Kind::Bad);
        assert!(f
            .observe("3", &[stat("wlan0", LinkState::Down, false)])
            .is_empty());
        let e = f.observe("4", &[stat("wlan0", LinkState::Up, true)]);
        assert_eq!(e.len(), 2);
        assert_eq!(f.events.len(), 3);
    }

    #[test]
    fn new_and_vanished_links_are_noticed() {
        let mut f = Feed::default();
        f.observe("1", &[stat("wlan0", LinkState::Up, false)]);
        let e = f.observe("2", &[stat("usb0", LinkState::Up, false)]);
        assert_eq!(e.len(), 2);
    }
}
