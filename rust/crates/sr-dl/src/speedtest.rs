//! Measure each connection's download speed, then all together, with the same pinned fetcher.

use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::fetch::Fetcher;

/// A big file from a public speed-test host; only the first seconds are read. Cloudflare now
/// rejects files of 100 MB and more, so 50 MB is the largest that is reliably served.
pub const DEFAULT_URL: &str = "https://speed.cloudflare.com/__down?bytes=50000000";

/// Megabits per second for one link: bytes after the first chunk over the time since it.
pub fn measure(
    fetcher: &dyn Fetcher,
    link: usize,
    url: &str,
    window: Duration,
) -> Result<f64, String> {
    let first: std::cell::Cell<Option<Instant>> = std::cell::Cell::new(None);
    let bytes = AtomicU64::new(0);
    let started = Instant::now();
    let mut sink = |_: u64, data: &[u8]| {
        let now = Instant::now();
        if first.get().is_none() {
            first.set(Some(now));
        } else {
            bytes.fetch_add(data.len() as u64, Ordering::Relaxed);
        }
        now.duration_since(started) < window
    };
    fetcher
        .stream(link, url, &mut sink)
        .map_err(|e| e.to_string())?;
    let secs = first
        .get()
        .ok_or_else(|| "no data received".to_string())?
        .elapsed()
        .as_secs_f64();
    let got = bytes.load(Ordering::Relaxed);
    if got == 0 || secs <= 0.0 {
        return Err("too little data to measure".into());
    }
    Ok(got as f64 * 8.0 / 1e6 / secs)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub per_link: Vec<(String, Result<f64, String>)>,
    /// All links at the same time; the sum of what each one managed.
    pub combined: Result<f64, String>,
}

/// One link after another, then everything at once. `on_phase(label)` reports progress.
pub fn run(
    fetcher: &dyn Fetcher,
    names: &[String],
    url: &str,
    window: Duration,
    on_phase: &(dyn Fn(&str) + Sync),
) -> Report {
    let per_link = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            on_phase(n);
            (n.clone(), measure(fetcher, i, url, window))
        })
        .collect();
    on_phase("all together");
    let together: Vec<Result<f64, String>> = thread::scope(|s| {
        let handles: Vec<_> = (0..names.len())
            .map(|i| s.spawn(move || measure(fetcher, i, url, window)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("test crashed".into())))
            .collect()
    });
    let total: f64 = together.iter().filter_map(|r| r.as_ref().ok()).sum();
    let combined = if total > 0.0 {
        Ok(total)
    } else {
        Err("no connection produced a measurement".into())
    };
    Report { per_link, combined }
}

/// Shares from 1× to 5× in proportion to speed; a link that could not be measured gets `None`.
pub fn suggest_shares(speeds: &[Option<f64>]) -> Vec<Option<u32>> {
    let max = speeds.iter().flatten().copied().fold(0.0, f64::max);
    speeds
        .iter()
        .map(|s| {
            s.filter(|_| max > 0.0)
                .map(|v| ((5.0 * v / max).round() as u32).clamp(1, 5))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::{FetchError, Meta, Sink};

    /// Each link delivers 64 KiB chunks at its own pace until the sink says stop.
    struct Paced(Vec<Option<Duration>>);

    impl Fetcher for Paced {
        fn probe(&self, _: usize, _: &str) -> Result<Meta, FetchError> {
            unreachable!()
        }
        fn get_range(
            &self,
            link: usize,
            _: &str,
            _: u64,
            _: u64,
            _: Option<&Meta>,
            sink: Sink,
        ) -> Result<(), FetchError> {
            let gap = self.0[link].ok_or_else(|| FetchError::msg("link down"))?;
            let chunk = vec![0u8; 64 << 10];
            let mut pos = 0;
            while sink(pos, &chunk) {
                pos += chunk.len() as u64;
                thread::sleep(gap);
            }
            Ok(())
        }
    }

    #[test]
    fn faster_links_measure_faster_and_failures_are_reported() {
        let f = Paced(vec![
            Some(Duration::from_millis(5)),
            Some(Duration::from_millis(20)),
            None,
        ]);
        let names: Vec<String> = ["fast", "slow", "dead"].map(String::from).into();
        let r = run(&f, &names, "x", Duration::from_millis(300), &|_| {});
        let fast = r.per_link[0].1.clone().unwrap();
        let slow = r.per_link[1].1.clone().unwrap();
        assert!(fast > slow * 1.8, "{fast} vs {slow}");
        assert!(r.per_link[2].1.is_err());
        assert!(r.combined.unwrap() > fast, "combined adds the links up");
    }

    #[test]
    fn shares_follow_speed() {
        let s = suggest_shares(&[Some(100.0), Some(50.0), Some(1.0), None]);
        assert_eq!(s, [Some(5), Some(3), Some(1), None]);
        assert_eq!(suggest_shares(&[None, None]), [None, None]);
    }
}
