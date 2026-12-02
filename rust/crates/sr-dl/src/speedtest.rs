//! Measure each connection's download speed, then all together, with the same pinned fetcher.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use crate::fetch::Fetcher;

/// Test files, tried in order. Cloudflare's endpoint is served from a nearby data centre; it
/// refuses more than 50 MB in one request, so a stream that finishes early starts another. OVH's
/// file is the fallback when Cloudflare refuses or limits requests.
pub const URLS: [&str; 2] = [
    "https://speed.cloudflare.com/__down?bytes=50000000",
    "https://proof.ovh.net/files/100Mb.dat",
];

/// The first test file, for callers that test one URL.
pub const DEFAULT_URL: &str = URLS[0];

/// Downloads at once on each connection. One TCP stream rarely fills a fast or distant link.
pub const STREAMS: usize = 4;

/// How often the live speed is reported while a test runs.
pub const SAMPLE_EVERY: Duration = Duration::from_millis(250);

/// Megabits per second for one link.
pub fn measure(
    fetcher: &dyn Fetcher,
    link: usize,
    url: &str,
    window: Duration,
) -> Result<f64, String> {
    let never = AtomicBool::new(false);
    measure_counted(fetcher, link, &[url], window, &AtomicU64::new(0), &never)
}

/// Read with [`STREAMS`] downloads for `window` and return Mbit/s over the time after a short
/// warm-up (TCP starts slowly, and the first second would pull the number down). Every byte is
/// also added to `counter`, which the live graph reads. `stop` ends the test early.
fn measure_counted(
    fetcher: &dyn Fetcher,
    link: usize,
    urls: &[&str],
    window: Duration,
    counter: &AtomicU64,
    stop: &AtomicBool,
) -> Result<f64, String> {
    let started = Instant::now();
    let warm = started + (window / 6).min(Duration::from_secs(1));
    let deadline = started + window;
    let counted = AtomicU64::new(0);
    // Which test file works; a stream that is refused moves everyone to the next one.
    let url = AtomicUsize::new(0);
    let error: Mutex<Option<String>> = Mutex::new(None);
    thread::scope(|s| {
        for _ in 0..STREAMS {
            s.spawn(|| loop {
                let at = url.load(Ordering::Relaxed);
                let Some(current) = urls.get(at) else {
                    return;
                };
                let got = AtomicU64::new(0);
                let mut sink = |_: u64, data: &[u8]| {
                    let now = Instant::now();
                    let n = data.len() as u64;
                    counter.fetch_add(n, Ordering::Relaxed);
                    got.fetch_add(n, Ordering::Relaxed);
                    if now >= warm {
                        counted.fetch_add(n, Ordering::Relaxed);
                    }
                    now < deadline && !stop.load(Ordering::Relaxed)
                };
                let result = fetcher.stream(link, current, &mut sink);
                if Instant::now() >= deadline || stop.load(Ordering::Relaxed) {
                    return;
                }
                match result {
                    // The file ended before the time was up: read it again.
                    Ok(()) if got.load(Ordering::Relaxed) > 0 => {}
                    Ok(()) => return,
                    Err(e) => {
                        // Refused before any data: try the next test file, once for everyone.
                        if got.load(Ordering::Relaxed) == 0 && at + 1 < urls.len() {
                            let _ = url.compare_exchange(
                                at,
                                at + 1,
                                Ordering::Relaxed,
                                Ordering::Relaxed,
                            );
                            continue;
                        }
                        error
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .get_or_insert(e.to_string());
                        return;
                    }
                }
            });
        }
    });
    let end = Instant::now().min(deadline);
    let secs = end.saturating_duration_since(warm).as_secs_f64();
    let bytes = counted.load(Ordering::Relaxed);
    if bytes == 0 || secs <= 0.0 {
        let why = error.into_inner().unwrap_or_else(|p| p.into_inner());
        return Err(why.unwrap_or_else(|| {
            if stop.load(Ordering::Relaxed) {
                "stopped".into()
            } else {
                "no data received".into()
            }
        }));
    }
    Ok(bytes as f64 * 8.0 / 1e6 / secs)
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
/// Setting `stop` ends the test; phases not reached report "stopped".
#[allow(clippy::too_many_arguments)]
pub fn run(
    fetcher: &dyn Fetcher,
    names: &[String],
    urls: &[&str],
    window: Duration,
    stop: &AtomicBool,
    on_phase: &(dyn Fn(&str) + Sync),
    on_sample: &(dyn Fn(usize, f32) + Sync),
) -> Report {
    let mut samples = Vec::new();
    let per_link = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if stop.load(Ordering::Relaxed) {
                samples.push(Vec::new());
                return (n.clone(), Err("stopped".to_owned()));
            }
            on_phase(n);
            let (r, got) = sampled(i, on_sample, |c| {
                measure_counted(fetcher, i, urls, window, c, stop)
            });
            samples.push(got);
            (n.clone(), r)
        })
        .collect();
    if stop.load(Ordering::Relaxed) {
        samples.push(Vec::new());
        return Report {
            per_link,
            combined: Err("stopped".into()),
            samples,
        };
    }
    on_phase("all together");
    let (together, got): (Vec<Result<f64, String>>, _) =
        sampled(names.len(), on_sample, |counter| {
            thread::scope(|s| {
                let handles: Vec<_> = (0..names.len())
                    .map(|i| {
                        s.spawn(move || measure_counted(fetcher, i, urls, window, counter, stop))
                    })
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
            &["x"],
            Duration::from_millis(600),
            &AtomicBool::new(false),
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

    /// Refuses one URL with 403 and streams any other.
    struct Picky(&'static str);

    impl Fetcher for Picky {
        fn probe(&self, _: usize, _: &str) -> Result<Meta, FetchError> {
            unreachable!()
        }
        fn get_range(
            &self,
            _: usize,
            url: &str,
            _: u64,
            _: u64,
            _: Option<&Meta>,
            sink: Sink,
        ) -> Result<(), FetchError> {
            if url == self.0 {
                return Err(FetchError {
                    status: Some(403),
                    ..FetchError::msg("server answered 403")
                });
            }
            let chunk = vec![0u8; 16 << 10];
            let mut pos = 0;
            while sink(pos, &chunk) {
                pos += chunk.len() as u64;
                thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        }
    }

    #[test]
    fn a_refused_test_file_falls_back_to_the_next() {
        let never = AtomicBool::new(false);
        let got = measure_counted(
            &Picky("first"),
            0,
            &["first", "second"],
            Duration::from_millis(400),
            &AtomicU64::new(0),
            &never,
        );
        assert!(got.is_ok_and(|v| v > 0.0));
        let only = measure_counted(
            &Picky("first"),
            0,
            &["first"],
            Duration::from_millis(400),
            &AtomicU64::new(0),
            &never,
        );
        assert_eq!(only.unwrap_err(), "server answered 403");
    }

    #[test]
    fn stopping_ends_the_test_and_marks_what_was_not_run() {
        let f = Paced(vec![Some(Duration::from_millis(5)); 3]);
        let names: Vec<String> = ["a", "b", "c"].map(String::from).into();
        let stop = AtomicBool::new(false);
        let begun = Instant::now();
        let r = run(
            &f,
            &names,
            &["x"],
            Duration::from_secs(5),
            &stop,
            &|phase| {
                if phase == "b" {
                    stop.store(true, Ordering::Relaxed);
                }
            },
            &|_, _| {},
        );
        assert!(
            begun.elapsed() < Duration::from_secs(8),
            "stopped well before 4 × 5 s"
        );
        assert!(r.per_link[0].1.is_ok());
        assert_eq!(r.per_link[2].1, Err("stopped".into()));
        assert_eq!(r.combined, Err("stopped".into()));
        assert_eq!(r.samples.len(), 4);
    }

    #[test]
    fn shares_follow_speed() {
        let s = suggest_shares(&[Some(100.0), Some(50.0), Some(1.0), None]);
        assert_eq!(s, [Some(5), Some(3), Some(1), None]);
        assert_eq!(suggest_shares(&[None, None]), [None, None]);
    }
}
