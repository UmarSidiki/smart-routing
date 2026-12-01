//! Data allowances per connection: how much may be carried per day, week or month, and how far
//! into the current period it has got. Dates come from a Unix timestamp, so tests need no clock.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const BYTES_PER_GB: f64 = 1_000_000_000.0;
/// Warn at this fraction; stop new flows at 1.0.
pub const WARN_AT: f64 = 0.8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    Day,
    Week,
    #[default]
    Month,
}

impl Period {
    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }
}

/// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days(unix_secs: i64) -> i64 {
    unix_secs.div_euclid(86_400)
}

fn date_key(unix_secs: i64) -> String {
    let (y, m, d) = civil_from_days(days(unix_secs));
    format!("{y:04}-{m:02}-{d:02}")
}

fn month_key(unix_secs: i64) -> String {
    let (y, m, _) = civil_from_days(days(unix_secs));
    format!("{y:04}-{m:02}")
}

/// Monday of the week that contains `unix_secs`, as a date key.
fn week_key(unix_secs: i64) -> String {
    let d = days(unix_secs);
    // 1970-01-01 was a Thursday, so Monday is three days earlier in the week numbering.
    let monday = d - (d + 3).rem_euclid(7);
    date_key(monday * 86_400)
}

/// The key that identifies the allowance period `unix_secs` falls in.
pub fn period_key(unix_secs: i64, period: Period) -> String {
    match period {
        Period::Day => date_key(unix_secs),
        Period::Week => week_key(unix_secs),
        Period::Month => month_key(unix_secs),
    }
}

/// How much of the allowance is used, from 0.0 (none or unlimited) to 1.0 and beyond.
pub fn fraction(used: u64, allowance_gb: f64) -> f64 {
    if allowance_gb <= 0.0 {
        return 0.0;
    }
    used as f64 / (allowance_gb * BYTES_PER_GB)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Free,
    Near,
    Used,
}

pub fn level(used: u64, allowance_gb: f64) -> Level {
    let f = fraction(used, allowance_gb);
    if f >= 1.0 {
        Level::Used
    } else if f >= WARN_AT {
        Level::Near
    } else {
        Level::Free
    }
}

/// What a connection has carried in its current period.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The period this count belongs to; a different key starts it again.
    pub period: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub links: BTreeMap<String, Entry>,
}

impl Usage {
    /// Add carried bytes; a new period starts counting from zero.
    pub fn add(&mut self, link: &str, period: &str, bytes: u64) {
        let entry = self.links.entry(link.to_owned()).or_default();
        if entry.period != period {
            entry.period = period.to_owned();
            entry.bytes = 0;
        }
        entry.bytes += bytes;
    }

    /// Bytes carried in `period`, rolling the entry over if the period is new.
    pub fn used(&mut self, link: &str, period: &str) -> u64 {
        let entry = self.links.entry(link.to_owned()).or_default();
        if entry.period != period {
            entry.period = period.to_owned();
            entry.bytes = 0;
        }
        entry.bytes
    }

    /// Forget what a link has carried; the next period starts now.
    pub fn reset(&mut self, link: &str, period: &str) {
        self.links.insert(
            link.to_owned(),
            Entry {
                period: period.to_owned(),
                bytes: 0,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_keys_follow_day_week_and_month_boundaries() {
        assert_eq!(period_key(0, Period::Day), "1970-01-01");
        assert_eq!(period_key(86_399, Period::Day), "1970-01-01");
        assert_eq!(period_key(86_400, Period::Day), "1970-01-02");
        // 1970-01-01 was a Thursday, so that week started on Monday 1969-12-29.
        assert_eq!(period_key(0, Period::Week), "1969-12-29");
        assert_eq!(period_key(3 * 86_400, Period::Week), "1969-12-29");
        assert_eq!(period_key(4 * 86_400, Period::Week), "1970-01-05");
        assert_eq!(period_key(0, Period::Month), "1970-01");
        assert_eq!(period_key(31 * 86_400, Period::Month), "1970-02");
    }

    #[test]
    fn a_known_date_round_trips() {
        // 2023-11-14 22:13:20 UTC
        assert_eq!(period_key(1_700_000_000, Period::Day), "2023-11-14");
        assert_eq!(period_key(1_700_000_000, Period::Month), "2023-11");
        assert_eq!(period_key(0, Period::Month), "1970-01");
    }

    #[test]
    fn usage_rolls_over_when_the_period_changes() {
        let mut u = Usage::default();
        u.add("wlan0", "1970-01", 500);
        u.add("wlan0", "1970-01", 500);
        assert_eq!(u.used("wlan0", "1970-01"), 1000);
        assert_eq!(u.used("wlan0", "1970-02"), 0);
        u.add("wlan0", "1970-02", 7);
        assert_eq!(u.used("wlan0", "1970-02"), 7);
    }

    #[test]
    fn levels_warn_at_eighty_percent_and_stop_at_the_limit() {
        let gb = 1.0;
        assert_eq!(level(0, gb), Level::Free);
        assert_eq!(level(799_999_999, gb), Level::Free);
        assert_eq!(level(800_000_000, gb), Level::Near);
        assert_eq!(level(999_999_999, gb), Level::Near);
        assert_eq!(level(1_000_000_000, gb), Level::Used);
        assert_eq!(level(5_000_000_000, 0.0), Level::Free);
    }

    #[test]
    fn reset_starts_from_zero() {
        let mut u = Usage::default();
        u.add("a", "k", 10);
        u.reset("a", "k");
        assert_eq!(u.used("a", "k"), 0);
    }
}
