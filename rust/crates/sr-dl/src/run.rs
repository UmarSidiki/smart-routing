use std::fs::OpenOptions;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use sr_core::download::{backoff, Plan, START_STREAMS_PER_NETWORK};
use sr_core::limits::{Direction, Limits};

use crate::fetch::{FetchError, Fetcher, Meta};

#[cfg(unix)]
fn write_at(file: &std::fs::File, data: &[u8], offset: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, data, offset)
}

#[cfg(windows)]
fn write_at(file: &std::fs::File, mut data: &[u8], mut offset: u64) -> std::io::Result<()> {
    while !data.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_write(file, data, offset)?;
        data = &data[n..];
        offset += n as u64;
    }
    Ok(())
}

pub struct Options {
    pub streams_per_link: u32,
    pub max_attempts: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            streams_per_link: START_STREAMS_PER_NETWORK,
            max_attempts: 6,
        }
    }
}

#[derive(Debug)]
pub struct Stats {
    pub bytes: u64,
    pub secs: f64,
    pub per_link: Vec<u64>,
}

struct Shared<'a> {
    fetcher: &'a dyn Fetcher,
    url: &'a str,
    names: &'a [String],
    file: std::fs::File,
    plan: Mutex<Plan>,
    limits: Option<&'a Mutex<Limits>>,
    started: Instant,
    per_link: Vec<AtomicU64>,
    dead: Vec<AtomicBool>,
    last_error: Mutex<Option<String>>,
    on_progress: &'a (dyn Fn(u64, u64) + Sync),
    total: u64,
    meta: Meta,
    max_attempts: u32,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared<'_> {
    fn elapsed(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    fn rate(&self, link: usize) -> f64 {
        self.per_link[link].load(Ordering::Relaxed) as f64 / self.elapsed().max(0.5)
    }

    fn all_dead(&self) -> bool {
        self.dead.iter().all(|d| d.load(Ordering::Relaxed))
    }

    fn fetch_block(&self, link: usize, block: u64) -> Result<(), FetchError> {
        let (start, end) = {
            let p = lock(&self.plan);
            let b = p
                .block(block)
                .ok_or_else(|| FetchError::msg("block vanished"))?;
            (b.start + b.received, b.end)
        };
        if start >= end {
            return Ok(());
        }
        let mut sink = |offset: u64, data: &[u8]| {
            if write_at(&self.file, data, offset).is_err() {
                return false;
            }
            self.per_link[link].fetch_add(data.len() as u64, Ordering::Relaxed);
            if let Some(l) = self.limits {
                let wait = lock(l).reserve(&self.names[link], Direction::Down, data.len());
                if wait > 0.0 {
                    thread::sleep(Duration::from_secs_f64(wait));
                }
            }
            let mut p = lock(&self.plan);
            p.advance_to(block, offset + data.len() as u64);
            // The block's end may have shrunk because another connection took its back half.
            let more = p.block(block).is_some_and(|b| b.remaining() > 0);
            drop(p);
            (self.on_progress)(
                self.per_link
                    .iter()
                    .map(|a| a.load(Ordering::Relaxed))
                    .sum(),
                self.total,
            );
            more
        };
        self.fetcher
            .get_range(link, self.url, start, end, Some(&self.meta), &mut sink)
    }

    fn stream(&self, link: usize) {
        let mut attempt = 0u32;
        let mut jitter = (link as u64 + 1).wrapping_mul(0x9E37_79B9);
        loop {
            if self.dead[link].load(Ordering::Relaxed) || self.all_dead() {
                return;
            }
            let claim = {
                let mut p = lock(&self.plan);
                if p.done() {
                    return;
                }
                p.claim(link, self.elapsed(), self.rate(link), &|n| self.rate(n))
            };
            let Some(claim) = claim else {
                thread::sleep(Duration::from_millis(50));
                continue;
            };
            let block = match claim {
                sr_core::download::Claim::Primary { block }
                | sr_core::download::Claim::Hedge { block }
                | sr_core::download::Claim::Split { block } => block,
            };
            let result = self.fetch_block(link, block);
            lock(&self.plan).release(block, link);
            match result {
                Ok(()) => attempt = 0,
                Err(e) => {
                    *lock(&self.last_error) = Some(format!("{}: {e}", self.names[link]));
                    attempt += 1;
                    if !e.retryable() || attempt >= self.max_attempts {
                        self.dead[link].store(true, Ordering::Relaxed);
                        return;
                    }
                    jitter = jitter
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let j = (jitter >> 11) as f64 / (1u64 << 53) as f64;
                    thread::sleep(Duration::from_secs_f64(backoff(
                        attempt - 1,
                        e.retry_after,
                        j,
                    )));
                }
            }
        }
    }
}

/// Download `url` to `dest` over `links` (interface names), several connections per link.
/// `on_progress(done, total)` is called from worker threads.
pub fn download(
    fetcher: &dyn Fetcher,
    url: &str,
    dest: &Path,
    links: &[String],
    limits: Option<&Mutex<Limits>>,
    opts: &Options,
    on_progress: &(dyn Fn(u64, u64) + Sync),
) -> Result<Stats, String> {
    if links.is_empty() {
        return Err("no links to download over".into());
    }
    let meta = (0..links.len())
        .find_map(|i| fetcher.probe(i, url).ok())
        .ok_or_else(|| "could not reach the server through any link".to_string())?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(dest)
        .map_err(|e| format!("{}: {e}", dest.display()))?;
    file.set_len(meta.len).map_err(|e| e.to_string())?;

    // A server without range support can only be read as one stream, over one link.
    let (use_links, streams, plan) = if meta.ranges {
        (
            links.len(),
            opts.streams_per_link.max(1),
            Plan::new(meta.len, links.len() as u32),
        )
    } else {
        (1, 1, Plan::single(meta.len))
    };
    let shared = Shared {
        fetcher,
        url,
        names: links,
        file,
        plan: Mutex::new(plan),
        limits,
        started: Instant::now(),
        per_link: (0..links.len()).map(|_| AtomicU64::new(0)).collect(),
        dead: (0..links.len()).map(|_| AtomicBool::new(false)).collect(),
        last_error: Mutex::new(None),
        on_progress,
        total: meta.len,
        meta: meta.clone(),
        max_attempts: opts.max_attempts,
    };
    thread::scope(|s| {
        // Interleave: every link gets its first stream before any gets a second.
        for _round in 0..streams {
            for link in 0..use_links {
                s.spawn({
                    let shared = &shared;
                    move || shared.stream(link)
                });
            }
        }
    });
    if !lock(&shared.plan).done() {
        let why = lock(&shared.last_error)
            .clone()
            .unwrap_or_else(|| "unknown error".into());
        return Err(format!("download incomplete ({why})"));
    }
    Ok(Stats {
        bytes: meta.len,
        secs: shared.elapsed(),
        per_link: shared
            .per_link
            .iter()
            .map(|a| a.load(Ordering::Relaxed))
            .collect(),
    })
}

#[cfg(test)]
mod tests;
