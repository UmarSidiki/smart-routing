//! Measure each connection's download speed, then all together, with the same pinned fetcher.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::fetch::Fetcher;

/// A big file from a public speed-test host; only the first seconds are read. OVH keeps a
/// stable 100 MB file, unlike Cloudflare's endpoint, which rate-limits and rejects big files.
pub const DEFAULT_URL: &str = "https://proof.ovh.net/files/100Mb.dat";

/// How often the live speed is reported while a test runs.
pub const SAMPLE_EVERY: Duration = Duration::from_millis(250);

/// Megabits per second for one link: bytes after the first chunk over the time since it.
pub fn measure(
    fetcher: &dyn Fetcher,
    link: usize,
    url: &str,
    window: Duration,
) -> Result<f64, String> {
    measure_counted(fetcher, link, url, window, &AtomicU64::new(0))
}

/// `measure`, also adding every byte received to `counter`, which the live graph reads.
fn measure_counted(
    fetcher: &dyn Fetcher,
    link: usize,
    url: &str,
    window: Duration,
    counter: &AtomicU64,
) -> Result<f64, String> {
    let first: std::cell::Cell<Option<Instant>> = std::cell::Cell::new(None);
    let bytes = AtomicU64::new(0);
    let started = Instant::now();
    let mut sink = |_: u64, data: &[u8]| {
        let now = Instant::now();
        counter.fetch_add(data.len() as u64, Ordering::Relaxed);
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
    /// The speed every `SAMPLE_EVERY`, in Mbit/s: one list per link in `per_link`'s order, then
    /// one for all together.
    pub samples: Vec<Vec<f32>>,
}

/// Run `work` while a second thread reports the speed `counter` shows every `SAMPLE_EVERY`.
fn sampled<T: Send>(
    phase: usize,
    on_sample: &(dyn Fn(usize, f32) + Sync),
    work: impl FnOnce(&AtomicU64) -> T + Send,
) -> (T, Vec<f32>) {
    let counter = AtomicU64::new(0);
    let done = AtomicBool::new(false);
    thread::scope(|s| {
        let sampler = s.spawn(|| {
            let mut samples = Vec::new();
            let mut last = (Instant::now(), 0u64);
            while !done.load(Ordering::Relaxed) {
                thread::sleep(SAMPLE_EVERY);
                let now = (Instant::now(), counter.load(Ordering::Relaxed));
                let secs = now.0.duration_since(last.0).as_secs_f64();
                let mbit = ((now.1 - last.1) as f64 * 8.0 / 1e6 / secs.max(1e-3)) as f32;
                last = now;
                samples.push(mbit);
                on_sample(phase, mbit);
            }
            samples
        });
        let out = work(&counter);
        done.store(true, Ordering::Relaxed);
        (out, sampler.join().unwrap_or_default())
    })
}

/// One link after another, then everything at once. `on_phase(label)` reports progress and
/// `on_sample(phase, mbit)` the live speed: phase `i` is link `i`, `names.len()` is all together.
pub fn run(
    fetcher: &dyn Fetcher,
    names: &[String],
    url: &str,
    window: Duration,
    on_phase: &(dyn Fn(&str) + Sync),
    on_sample: &(dyn Fn(usize, f32) + Sync),
) -> Report {
    let mut samples = Vec::new();
    let per_link = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            on_phase(n);
            let (r, got) = sampled(i, on_sample, |c| {
                measure_counted(fetcher, i, url, window, c)
            });
            samples.push(got);
            (n.clone(), r)
        })
        .collect();
    on_phase("all together");
    let (together, got): (Vec<Result<f64, String>>, _) =
        sampled(names.len(), on_sample, |counter| {
            thread::scope(|s| {
                let handles: Vec<_> = (0..names.len())
                    .map(|i| s.spawn(move || measure_counted(fetcher, i, url, window, counter)))
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap_or_else(|_| Err("test crashed".into())))
                    .collect()
            })
        });
    samples.push(got);
    let total: f64 = together.iter().filter_map(|r| r.as_ref().ok()).sum();
    let combined = if total > 0.0 {
        Ok(total)
    } else {
        Err("no connection produced a measurement".into())
    };
    Report {
        per_link,
        combined,
        samples,
    }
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
        let seen = std::sync::Mutex::new(Vec::new());
        let r = run(
            &f,
            &names,
            "x",
            Duration::from_millis(600),
            &|_| {},
            &|phase, mbit| seen.lock().unwrap().push((phase, mbit)),
        );
        assert_eq!(r.samples.len(), 4, "three links and all together");
        assert!(r.samples[0].iter().any(|v| *v > 0.0), "{:?}", r.samples);
        let seen = seen.into_inner().unwrap();
        assert!(
            seen.iter().any(|(p, _)| *p == 3),
            "live samples while all run together"
        );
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
