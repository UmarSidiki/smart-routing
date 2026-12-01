use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::fetch::{HttpFetcher, Meta, Sink};

fn byte(i: u64) -> u8 {
    (i.wrapping_mul(31) % 251) as u8
}

fn expected(len: u64) -> Vec<u8> {
    (0..len).map(byte).collect()
}

fn tmp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("sr-dl-{name}-{}", std::process::id()))
}

fn names(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("link{i}")).collect()
}

struct Fake {
    len: u64,
    ranges: bool,
    broken: Vec<usize>,
    calls: Vec<AtomicU32>,
}

impl Fake {
    fn new(len: u64, links: usize) -> Self {
        Self {
            len,
            ranges: true,
            broken: vec![],
            calls: (0..links).map(|_| AtomicU32::new(0)).collect(),
        }
    }
}

impl Fetcher for Fake {
    fn probe(&self, _: usize, _: &str) -> Result<Meta, FetchError> {
        Ok(Meta {
            len: self.len,
            ranges: self.ranges,
            validator: None,
        })
    }

    fn get_range(
        &self,
        link: usize,
        _: &str,
        start: u64,
        end: u64,
        _: Option<&Meta>,
        sink: Sink,
    ) -> Result<(), FetchError> {
        self.calls[link].fetch_add(1, Ordering::Relaxed);
        if self.broken.contains(&link) {
            return Err(FetchError {
                status: Some(404),
                retry_after: None,
                msg: "gone".into(),
                permanent: false,
            });
        }
        for off in (start..end).step_by(4096) {
            let stop = (off + 4096).min(end);
            let data: Vec<u8> = (off..stop).map(byte).collect();
            if !sink(off, &data) {
                break;
            }
        }
        Ok(())
    }
}

fn no_progress() -> impl Fn(u64, u64) + Sync {
    |_, _| {}
}

#[test]
fn file_is_assembled_exactly_across_links() {
    let len = 5 * (1 << 20) + 123;
    let fake = Fake::new(len, 3);
    let dest = tmp("exact");
    let stats = download(
        &fake,
        "u",
        &dest,
        &names(3),
        None,
        &Options {
            streams_per_link: 2,
            max_attempts: 3,
        },
        &no_progress(),
    )
    .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), expected(len));
    assert_eq!(stats.bytes, len);
    assert!(
        fake.calls.iter().all(|c| c.load(Ordering::Relaxed) > 0),
        "every link took part"
    );
    std::fs::remove_file(dest).ok();
}

#[test]
fn a_dead_link_does_not_stop_the_others() {
    let len = 3 * (1 << 20);
    let mut fake = Fake::new(len, 3);
    fake.broken = vec![1];
    let dest = tmp("dead");
    download(
        &fake,
        "u",
        &dest,
        &names(3),
        None,
        &Options {
            streams_per_link: 2,
            max_attempts: 3,
        },
        &no_progress(),
    )
    .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), expected(len));
    std::fs::remove_file(dest).ok();
}

#[test]
fn all_links_dead_is_an_error() {
    let mut fake = Fake::new(1 << 20, 2);
    fake.broken = vec![0, 1];
    let dest = tmp("alldead");
    let err = download(
        &fake,
        "u",
        &dest,
        &names(2),
        None,
        &Options {
            streams_per_link: 1,
            max_attempts: 2,
        },
        &no_progress(),
    )
    .unwrap_err();
    assert!(err.contains("incomplete"), "{err}");
    std::fs::remove_file(dest).ok();
}

#[test]
fn no_range_support_uses_one_stream() {
    let len = 2 * (1 << 20);
    let mut fake = Fake::new(len, 2);
    fake.ranges = false;
    let dest = tmp("single");
    download(
        &fake,
        "u",
        &dest,
        &names(2),
        None,
        &Options::default(),
        &no_progress(),
    )
    .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), expected(len));
    assert_eq!(fake.calls[0].load(Ordering::Relaxed), 1);
    assert_eq!(fake.calls[1].load(Ordering::Relaxed), 0);
    std::fs::remove_file(dest).ok();
}

/// Tiny HTTP/1.1 server with Range support, to exercise the real reqwest path end to end.
fn serve(len: u64, ranges: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || handle(stream, len, ranges));
        }
    });
    format!("http://{addr}/file")
}

fn handle(mut s: std::net::TcpStream, len: u64, ranges: bool) {
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if s.read(&mut b).unwrap_or(0) == 0 {
            return;
        }
        head.push(b[0]);
    }
    let text = String::from_utf8_lossy(&head).to_lowercase();
    let range = text
        .lines()
        .find_map(|l| l.strip_prefix("range: bytes="))
        .and_then(|r| {
            let (a, b) = r.trim().split_once('-')?;
            Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?))
        });
    let body = |a: u64, b: u64| -> Vec<u8> { (a..=b).map(byte).collect() };
    let reply = match range {
        Some((a, b)) if ranges => {
            let b = b.min(len - 1);
            let data = body(a, b);
            let h = format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{len}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len());
            [h.into_bytes(), data].concat()
        }
        _ => {
            let h =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n");
            [h.into_bytes(), body(0, len - 1)].concat()
        }
    };
    let _ = s.write_all(&reply);
}

#[test]
fn real_http_with_ranges() {
    let len = 3 * (1 << 20) + 7;
    let url = serve(len, true);
    let f = HttpFetcher::new(&[None, None]).unwrap();
    let dest = tmp("http");
    download(
        &f,
        &url,
        &dest,
        &names(2),
        None,
        &Options {
            streams_per_link: 3,
            max_attempts: 3,
        },
        &no_progress(),
    )
    .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), expected(len));
    std::fs::remove_file(dest).ok();
}

#[test]
fn real_http_without_ranges() {
    let len = 1 << 20;
    let url = serve(len, false);
    let f = HttpFetcher::new(&[None]).unwrap();
    let dest = tmp("http-norange");
    download(
        &f,
        &url,
        &dest,
        &names(1),
        None,
        &Options::default(),
        &no_progress(),
    )
    .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), expected(len));
    std::fs::remove_file(dest).ok();
}

#[test]
fn speed_cap_paces_the_download() {
    let len = 1 << 20;
    let fake = Fake::new(len, 1);
    let limits = Mutex::new(Limits::new(std::sync::Arc::new(
        sr_core::clock::SystemClock::new(),
    )));
    limits.lock().unwrap().set("link0", 40.0); // 5 MB/s -> ~0.15s for the bytes beyond the burst
    let dest = tmp("cap");
    let t = Instant::now();
    download(
        &fake,
        "u",
        &dest,
        &names(1),
        Some(&limits),
        &Options {
            streams_per_link: 1,
            max_attempts: 1,
        },
        &no_progress(),
    )
    .unwrap();
    assert!(t.elapsed().as_secs_f64() > 0.1, "{:?}", t.elapsed());
    std::fs::remove_file(dest).ok();
}
