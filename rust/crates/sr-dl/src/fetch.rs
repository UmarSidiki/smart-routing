use std::io::Read;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::header::{
    HeaderMap, CONTENT_LENGTH, CONTENT_RANGE, ETAG, LAST_MODIFIED, RANGE, RETRY_AFTER,
};
use reqwest::StatusCode;

#[derive(Clone, Debug)]
pub struct Meta {
    pub len: u64,
    pub ranges: bool,
    /// ETag or Last-Modified from the probe, so every later range can be checked against it.
    pub validator: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FetchError {
    pub status: Option<u16>,
    pub retry_after: Option<f64>,
    pub msg: String,
    /// Retrying cannot help, for example because the file changed while it was downloading.
    pub permanent: bool,
}

impl FetchError {
    pub fn msg(msg: impl Into<String>) -> Self {
        Self {
            status: None,
            retry_after: None,
            msg: msg.into(),
            permanent: false,
        }
    }

    fn permanent(msg: impl Into<String>) -> Self {
        Self {
            permanent: true,
            ..Self::msg(msg)
        }
    }

    /// Worth retrying on the same link: network trouble or a transient HTTP status.
    pub fn retryable(&self) -> bool {
        !self.permanent && self.status.is_none_or(sr_core::download::is_transient)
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
    /// Fetch `start..end`. When `expected` is given, a reply whose validator or total size does
    /// not match it is rejected, so one file is never stitched from two versions.
    fn get_range(
        &self,
        link: usize,
        url: &str,
        start: u64,
        end: u64,
        expected: Option<&Meta>,
        sink: Sink,
    ) -> Result<(), FetchError>;

    /// Read the start of the file as one plain response, with no `Range` header. Some servers
    /// (Cloudflare's speed endpoint among them) reject a huge range but stream a normal GET.
    fn stream(&self, link: usize, url: &str, sink: Sink) -> Result<(), FetchError> {
        self.get_range(link, url, 0, 1 << 40, None, sink)
    }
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
                #[cfg(windows)]
                let _ = iface;
                #[cfg_attr(windows, allow(unused_mut))]
                let mut b = Client::builder()
                    .connect_timeout(Duration::from_secs(8))
                    .timeout(None::<Duration>)
                    .pool_max_idle_per_host(32);
                // reqwest binds to an adapter on Unix only; on Windows every client is unbound
                // (a known gap, see docs/requirements.md).
                #[cfg(unix)]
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
    let msg = if status == StatusCode::TOO_MANY_REQUESTS {
        "the server is limiting requests, try again in a few minutes".to_owned()
    } else {
        format!("server answered {status}")
    };
    FetchError {
        status: Some(status.as_u16()),
        retry_after,
        msg,
        permanent: false,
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

fn header_text(headers: &HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    headers
        .get(name)?
        .to_str()
        .ok()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// ETag when there is one, otherwise Last-Modified, tagged so the two cannot be confused.
fn validator(headers: &HeaderMap) -> Option<String> {
    if let Some(etag) = header_text(headers, ETAG) {
        return Some(format!("etag:{etag}"));
    }
    header_text(headers, LAST_MODIFIED).map(|m| format!("last-modified:{m}"))
}

fn total_from_content_range(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(CONTENT_RANGE)?
        .to_str()
        .ok()?
        .rsplit('/')
        .next()?
        .trim()
        .parse()
        .ok()
}

/// Reject a reply that belongs to a different version of the file than the probe saw.
fn check_unchanged(expected: &Meta, headers: &HeaderMap) -> Result<(), FetchError> {
    if let Some(want) = &expected.validator {
        let got = validator(headers);
        if got.as_deref() != Some(want.as_str()) {
            return Err(FetchError::permanent(
                "the file changed on the server while it was downloading; start again",
            ));
        }
    }
    if let Some(total) = total_from_content_range(headers) {
        if total != expected.len {
            return Err(FetchError::permanent(
                "the file changed size on the server while it was downloading; start again",
            ));
        }
    }
    Ok(())
}

impl Fetcher for HttpFetcher {
    fn probe(&self, link: usize, url: &str) -> Result<Meta, FetchError> {
        // Some hosts answer a tiny range with the whole file, so ask for a useful first block.
        let mut resp = self
            .client(link)?
            .get(url)
            .header(RANGE, "bytes=0-1023")
            .send()
            .map_err(|e| FetchError::msg(e.to_string()))?;
        // A proxy or CDN may refuse Range but still serve the file plainly.
        if resp.status() == StatusCode::FORBIDDEN {
            resp = self
                .client(link)?
                .get(url)
                .send()
                .map_err(|e| FetchError::msg(e.to_string()))?;
        }
        let status = resp.status();
        let validator = validator(resp.headers());
        if status == StatusCode::PARTIAL_CONTENT {
            let total = total_from_content_range(resp.headers())
                .ok_or_else(|| FetchError::msg("server sent no total size"))?;
            return Ok(Meta {
                len: total,
                ranges: true,
                validator,
            });
        }
        if status.is_success() {
            let len = resp
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok());
            return len
                .map(|len| Meta {
                    len,
                    ranges: false,
                    validator,
                })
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
        expected: Option<&Meta>,
        sink: Sink,
    ) -> Result<(), FetchError> {
        let mut resp = self
            .client(link)?
            .get(url)
            .header(RANGE, format!("bytes={start}-{}", end - 1))
            .send()
            .map_err(|e| FetchError::msg(e.to_string()))?;
        let status = resp.status();
        match status {
            StatusCode::PARTIAL_CONTENT => {
                if let Some(meta) = expected {
                    check_unchanged(meta, resp.headers())?;
                }
            }
            // A caller that did not probe (the speed test) or a server without ranges may read a
            // plain 200 from the start.
            StatusCode::OK if start == 0 && expected.is_none_or(|m| !m.ranges) => {}
            _ => return Err(status_error(status, retry_after(&resp))),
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

    fn stream(&self, link: usize, url: &str, sink: Sink) -> Result<(), FetchError> {
        let mut resp = self
            .client(link)?
            .get(url)
            .send()
            .map_err(|e| FetchError::msg(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(status_error(resp.status(), retry_after(&resp)));
        }
        let mut buf = vec![0u8; 64 << 10];
        let mut pos = 0u64;
        loop {
            let n = resp
                .read(&mut buf)
                .map_err(|e| FetchError::msg(e.to_string()))?;
            if n == 0 {
                return Ok(());
            }
            let start = pos;
            pos += n as u64;
            if !sink(start, &buf[..n]) {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use reqwest::header::{HeaderValue, ETAG, LAST_MODIFIED};

    use super::*;

    fn meta(len: u64, validator: &str) -> Meta {
        Meta {
            len,
            ranges: true,
            validator: Some(validator.into()),
        }
    }

    fn headers(pairs: &[(reqwest::header::HeaderName, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (name, value) in pairs {
            h.insert(name.clone(), HeaderValue::from_static(value));
        }
        h
    }

    #[test]
    fn a_matching_etag_is_accepted() {
        let h = headers(&[(ETAG, "\"abc\"")]);
        assert!(check_unchanged(&meta(10, "etag:\"abc\""), &h).is_ok());
    }

    #[test]
    fn a_changed_etag_is_a_permanent_error() {
        let h = headers(&[(ETAG, "\"def\"")]);
        let e = check_unchanged(&meta(10, "etag:\"abc\""), &h).unwrap_err();
        assert!(e.permanent && !e.retryable(), "{e:?}");
        assert!(e.msg.contains("changed"));
    }

    #[test]
    fn last_modified_is_the_fallback_validator() {
        let h = headers(&[(LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")]);
        assert!(
            check_unchanged(&meta(10, "last-modified:Wed, 21 Oct 2015 07:28:00 GMT"), &h).is_ok()
        );
    }

    #[test]
    fn a_size_change_is_rejected_even_without_a_validator() {
        let h = headers(&[(CONTENT_RANGE, "bytes 0-9/20")]);
        let e = check_unchanged(
            &Meta {
                len: 30,
                ranges: true,
                validator: None,
            },
            &h,
        )
        .unwrap_err();
        assert!(e.permanent);
    }

    #[test]
    fn too_many_requests_says_what_to_do() {
        let e = status_error(StatusCode::TOO_MANY_REQUESTS, Some(30.0));
        assert!(e.msg.contains("try again in a few minutes"), "{}", e.msg);
        assert_eq!(e.retry_after, Some(30.0));
        assert!(e.retryable());
    }
}
