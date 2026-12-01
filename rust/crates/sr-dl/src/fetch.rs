use std::io::Read;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, RANGE, RETRY_AFTER};
use reqwest::StatusCode;

#[derive(Clone, Debug)]
pub struct Meta {
    pub len: u64,
    pub ranges: bool,
}

#[derive(Clone, Debug)]
pub struct FetchError {
    pub status: Option<u16>,
    pub retry_after: Option<f64>,
    pub msg: String,
}

impl FetchError {
    pub fn msg(msg: impl Into<String>) -> Self {
        Self {
            status: None,
            retry_after: None,
            msg: msg.into(),
        }
    }

    /// Worth retrying on the same link: network trouble or a transient HTTP status.
    pub fn retryable(&self) -> bool {
        self.status.is_none_or(sr_core::download::is_transient)
    }
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.msg)
    }
}

/// Receives `(file offset, bytes)`; return false to stop reading this response.
pub type Sink<'a> = &'a mut dyn FnMut(u64, &[u8]) -> bool;

/// Network access, one logical link per index. A trait so the scheduler logic is testable offline.
pub trait Fetcher: Send + Sync {
    fn probe(&self, link: usize, url: &str) -> Result<Meta, FetchError>;
    fn get_range(
        &self,
        link: usize,
        url: &str,
        start: u64,
        end: u64,
        sink: Sink,
    ) -> Result<(), FetchError>;
}

/// reqwest clients, each bound to one network interface with `SO_BINDTODEVICE`.
pub struct HttpFetcher {
    clients: Vec<Client>,
}

impl HttpFetcher {
    /// `None` leaves a client unbound (uses the default route).
    pub fn new(interfaces: &[Option<String>]) -> Result<Self, FetchError> {
        let clients = interfaces
            .iter()
            .map(|iface| {
                let mut b = Client::builder()
                    .connect_timeout(Duration::from_secs(8))
                    .timeout(None::<Duration>)
                    .pool_max_idle_per_host(32);
                if let Some(name) = iface {
                    b = b.interface(name);
                }
                b.build()
                    .map_err(|e| FetchError::msg(format!("http client: {e}")))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { clients })
    }

    fn client(&self, link: usize) -> Result<&Client, FetchError> {
        self.clients
            .get(link)
            .ok_or_else(|| FetchError::msg("no such link"))
    }
}

fn status_error(status: StatusCode, retry_after: Option<f64>) -> FetchError {
    FetchError {
        status: Some(status.as_u16()),
        retry_after,
        msg: format!("server answered {status}"),
    }
}

fn retry_after(resp: &reqwest::blocking::Response) -> Option<f64> {
    resp.headers()
        .get(RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}

impl Fetcher for HttpFetcher {
    fn probe(&self, link: usize, url: &str) -> Result<Meta, FetchError> {
        let resp = self
            .client(link)?
            .get(url)
            .header(RANGE, "bytes=0-0")
            .send()
            .map_err(|e| FetchError::msg(e.to_string()))?;
        let status = resp.status();
        if status == StatusCode::PARTIAL_CONTENT {
            let total = resp
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit('/').next())
                .and_then(|t| t.parse().ok())
                .ok_or_else(|| FetchError::msg("server sent no total size"))?;
            return Ok(Meta {
                len: total,
                ranges: true,
            });
        }
        if status.is_success() {
            let len = resp
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok());
            return len
                .map(|len| Meta { len, ranges: false })
                .ok_or_else(|| FetchError::msg("server sent no size"));
        }
        Err(status_error(status, retry_after(&resp)))
    }

    fn get_range(
        &self,
        link: usize,
        url: &str,
        start: u64,
        end: u64,
        sink: Sink,
    ) -> Result<(), FetchError> {
        let mut resp = self
            .client(link)?
            .get(url)
            .header(RANGE, format!("bytes={start}-{}", end - 1))
            .send()
            .map_err(|e| FetchError::msg(e.to_string()))?;
        let status = resp.status();
        let whole_file_ok = status == StatusCode::OK && start == 0;
        if status != StatusCode::PARTIAL_CONTENT && !whole_file_ok {
            return Err(status_error(status, retry_after(&resp)));
        }
        let mut buf = vec![0u8; 64 << 10];
        let mut pos = start;
        while pos < end {
            let n = resp
                .read(&mut buf)
                .map_err(|e| FetchError::msg(e.to_string()))?;
            if n == 0 {
                return Err(FetchError::msg("connection closed early"));
            }
            let take = n.min((end - pos) as usize);
            if !sink(pos, &buf[..take]) {
                return Ok(());
            }
            pos += take as u64;
        }
        Ok(())
    }
}
