//! Per-adapter speed caps as token buckets, one per direction, shared by all flows and
//! families on that adapter. Nothing sleeps here: `reserve` returns how long the caller
//! must wait, so the same code serves blocking and async data paths.

use std::collections::HashMap;
use std::sync::Arc;

use crate::clock::Clock;

pub const BYTES_PER_MBIT: f64 = 1_000_000.0 / 8.0;
const CHUNK_MIN: usize = 16 << 10;
const CHUNK_MAX: usize = 1 << 20;
const CHUNK_SECS: f64 = 0.005;
const BURST_MIN: f64 = (16 << 10) as f64;
const BURST_SECS: f64 = 0.05;
/// Datagrams this small skip the bucket so DNS, mDNS and calls stay responsive under bulk load.
pub const SMALL_DATAGRAM: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Down,
    Up,
}

#[derive(Clone, Debug)]
struct Bucket {
    rate: f64,
    burst: f64,
    tokens: f64,
    last: f64,
}

impl Bucket {
    fn new(rate: f64, now: f64) -> Self {
        let burst = BURST_MIN.max(rate * BURST_SECS);
        Self {
            rate,
            burst,
            tokens: burst,
            last: now,
        }
    }

    /// Take `n` bytes; returns seconds to wait before sending them.
    fn take(&mut self, n: f64, now: f64) -> f64 {
        self.tokens = (self.tokens + (now - self.last).max(0.0) * self.rate).min(self.burst);
        self.last = now;
        if n <= self.tokens {
            self.tokens -= n;
            return 0.0;
        }
        let wait = (n - self.tokens) / self.rate;
        self.tokens = 0.0;
        self.last = now + wait;
        wait
    }
}

#[derive(Clone, Debug)]
struct Pair {
    mbit: f64,
    down: Bucket,
    up: Bucket,
    chunk: usize,
}

/// Caps per adapter in Mbit/s. Missing adapter or 0 means unlimited.
pub struct Limits {
    clock: Arc<dyn Clock>,
    pairs: HashMap<String, Pair>,
    /// One bucket per app on top of the link's, keyed by app id.
    apps: HashMap<String, Pair>,
}

impl Limits {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            pairs: HashMap::new(),
            apps: HashMap::new(),
        }
    }

    fn make(&self, mbit: f64) -> Pair {
        let rate = mbit * BYTES_PER_MBIT;
        let now = self.clock.now();
        let chunk = ((rate * CHUNK_SECS) as usize).clamp(CHUNK_MIN, CHUNK_MAX);
        Pair {
            mbit,
            down: Bucket::new(rate, now),
            up: Bucket::new(rate, now),
            chunk,
        }
    }

    /// Set or clear one adapter's cap. The bucket is replaced as a whole.
    pub fn set(&mut self, name: &str, mbit: f64) {
        if mbit > 0.0 && !name.is_empty() {
            let pair = self.make(mbit);
            self.pairs.insert(name.to_owned(), pair);
        } else {
            self.pairs.remove(name);
        }
    }

    /// Replace every cap at once.
    pub fn set_all(&mut self, caps: &HashMap<String, f64>) {
        self.pairs.clear();
        for (name, mbit) in caps {
            self.set(name, *mbit);
        }
    }

    pub fn get(&self, name: &str) -> f64 {
        self.pairs.get(name).map_or(0.0, |p| p.mbit)
    }

    /// Chunk size a paced writer should use for this adapter.
    pub fn chunk(&self, name: &str) -> Option<usize> {
        self.pairs.get(name).map(|p| p.chunk)
    }

    /// Seconds to wait before moving `n` bytes through `name` in `dir`.
    pub fn reserve(&mut self, name: &str, dir: Direction, n: usize) -> f64 {
        let now = self.clock.now();
        let Some(pair) = self.pairs.get_mut(name) else {
            return 0.0;
        };
        let bucket = match dir {
            Direction::Down => &mut pair.down,
            Direction::Up => &mut pair.up,
        };
        bucket.take(n as f64, now)
    }

    /// Like `reserve`, but small datagrams are free.
    pub fn reserve_packet(&mut self, name: &str, dir: Direction, n: usize) -> f64 {
        if n <= SMALL_DATAGRAM {
            0.0
        } else {
            self.reserve(name, dir, n)
        }
    }

    /// Set one app's cap, or clear it with 0.
    pub fn set_app(&mut self, app: &str, mbit: f64) {
        if mbit > 0.0 && !app.is_empty() {
            let pair = self.make(mbit);
            self.apps.insert(app.to_owned(), pair);
        } else {
            self.apps.remove(app);
        }
    }

    pub fn set_apps(&mut self, caps: &HashMap<String, f64>) {
        self.apps.clear();
        for (app, mbit) in caps {
            self.set_app(app, *mbit);
        }
    }

    /// Seconds to wait before moving `n` bytes for an app.
    pub fn reserve_app(&mut self, app: &str, dir: Direction, n: usize) -> f64 {
        let now = self.clock.now();
        let Some(pair) = self.apps.get_mut(app) else {
            return 0.0;
        };
        let bucket = match dir {
            Direction::Down => &mut pair.down,
            Direction::Up => &mut pair.up,
        };
        bucket.take(n as f64, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    fn limits(clock: &ManualClock) -> Limits {
        Limits::new(Arc::new(clock.clone()))
    }

    #[test]
    fn unlimited_never_waits() {
        let c = ManualClock::default();
        let mut l = limits(&c);
        assert_eq!(l.reserve("a", Direction::Down, 10_000_000), 0.0);
    }

    #[test]
    fn burst_then_paces_to_rate() {
        let c = ManualClock::default();
        let mut l = limits(&c);
        l.set("a", 8.0); // 1 MB/s, burst 50 KB
        assert_eq!(l.reserve("a", Direction::Down, 50_000), 0.0);
        let wait = l.reserve("a", Direction::Down, 100_000);
        assert!((wait - 0.1).abs() < 1e-9, "wait={wait}");
    }

    #[test]
    fn tokens_refill_over_time() {
        let c = ManualClock::default();
        let mut l = limits(&c);
        l.set("a", 8.0);
        l.reserve("a", Direction::Up, 50_000);
        c.advance(1.0);
        assert_eq!(l.reserve("a", Direction::Up, 50_000), 0.0);
    }

    #[test]
    fn directions_are_independent() {
        let c = ManualClock::default();
        let mut l = limits(&c);
        l.set("a", 8.0);
        l.reserve("a", Direction::Down, 50_000);
        assert_eq!(l.reserve("a", Direction::Up, 50_000), 0.0);
    }

    #[test]
    fn small_datagrams_are_free() {
        let c = ManualClock::default();
        let mut l = limits(&c);
        l.set("a", 0.1);
        l.reserve("a", Direction::Down, 1_000_000);
        assert_eq!(l.reserve_packet("a", Direction::Down, 400), 0.0);
    }

    #[test]
    fn an_app_cap_is_separate_from_the_link_cap() {
        let c = ManualClock::default();
        let mut l = limits(&c);
        l.set("a", 80.0);
        l.set_app("firefox", 0.8); // 100 KB/s
        assert_eq!(l.reserve_app("firefox", Direction::Down, 10_000), 0.0);
        let wait = l.reserve_app("firefox", Direction::Down, 100_000);
        assert!(wait > 0.8, "the app bucket paces this chunk, wait={wait}");
        assert_eq!(l.reserve("a", Direction::Down, 50_000), 0.0);
        l.set_app("firefox", 0.0);
        assert_eq!(l.reserve_app("firefox", Direction::Down, 1_000_000), 0.0);
    }

    #[test]
    fn zero_clears_cap() {
        let c = ManualClock::default();
        let mut l = limits(&c);
        l.set("a", 5.0);
        l.set("a", 0.0);
        assert_eq!(l.get("a"), 0.0);
    }
}
