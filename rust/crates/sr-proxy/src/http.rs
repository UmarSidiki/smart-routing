//! The HTTP side of the proxy port: `CONNECT host:port` tunnels (what browsers and `https_proxy`
//! send), plain `http://` requests in absolute form (what `http_proxy` and a browser's "HTTP proxy"
//! send for http sites), and `GET /stats` for live numbers.

use std::io::{self, Read};

const MAX_HEAD: usize = 8 << 10;

/// Headers that only make sense between the client and this proxy.
const HOP_BY_HOP: [&str; 4] = [
    "proxy-connection",
    "proxy-authorization",
    "connection",
    "keep-alive",
];

#[derive(Debug, PartialEq, Eq)]
pub enum Head {
    Connect {
        host: String,
        port: u16,
    },
    /// An `http://` request to pass on, with its head already rewritten for the origin server.
    Forward {
        host: String,
        port: u16,
        head: String,
    },
    Stats,
    Unsupported,
}

/// Read up to the blank line that ends the request head (one byte at a time: nothing past the
/// head may be consumed, since tunnel data or a request body can follow immediately).
pub fn read_head(r: &mut impl Read) -> io::Result<String> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        if buf.len() >= MAX_HEAD || r.read(&mut byte)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "bad request head",
            ));
        }
        buf.push(byte[0]);
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

pub fn parse(head: &str) -> Head {
    let mut parts = head.lines().next().unwrap_or("").split_whitespace();
    match (parts.next(), parts.next(), parts.next()) {
        (Some("CONNECT"), Some(target), _) => {
            split_target(target, None).map_or(Head::Unsupported, |(host, port)| Head::Connect {
                host,
                port,
            })
        }
        (Some("GET"), Some("/stats"), _) => Head::Stats,
        (Some(method), Some(target), Some(version)) if version.starts_with("HTTP/") => {
            forward(method, target, version, head).unwrap_or(Head::Unsupported)
        }
        _ => Head::Unsupported,
    }
}

/// `GET http://host[:port]/path HTTP/1.1` becomes `GET /path HTTP/1.1` with the client's headers,
/// minus the hop-by-hop ones, plus `Connection: close` so one request maps to one upstream
/// connection (the next request picks its own link).
fn forward(method: &str, target: &str, version: &str, head: &str) -> Option<Head> {
    let rest = target
        .get(..7)
        .filter(|s| s.eq_ignore_ascii_case("http://"))
        .map(|_| &target[7..])?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let (host, port) = split_target(authority, Some(80))?;
    let path = path.split('#').next().unwrap_or("");
    let path = match path {
        "" => "/".to_owned(),
        p if p.starts_with('?') => format!("/{p}"),
        p => p.to_owned(),
    };
    let mut out = format!("{method} {path} {version}\r\n");
    let mut has_host = false;
    for line in head.lines().skip(1).take_while(|l| !l.is_empty()) {
        let name = line.split(':').next().unwrap_or("").trim();
        if HOP_BY_HOP.iter().any(|h| name.eq_ignore_ascii_case(h)) {
            continue;
        }
        has_host |= name.eq_ignore_ascii_case("host");
        out.push_str(line);
        out.push_str("\r\n");
    }
    if !has_host {
        out.push_str(&format!("Host: {authority}\r\n"));
    }
    out.push_str("Connection: close\r\n\r\n");
    Some(Head::Forward {
        host,
        port,
        head: out,
    })
}

/// `host:port`, `[v6]:port`, and with a default port also `host` and `[v6]`.
fn split_target(target: &str, default_port: Option<u16>) -> Option<(String, u16)> {
    let (host, port) = if let Some(rest) = target.strip_prefix('[') {
        let (host, tail) = rest.split_once(']')?;
        let port = match tail.strip_prefix(':') {
            Some(p) => p.parse().ok()?,
            None if tail.is_empty() => default_port?,
            None => return None,
        };
        (host, port)
    } else {
        match target.rsplit_once(':') {
            Some((host, p)) if !host.contains(':') => (host, p.parse().ok()?),
            Some(_) => return None,
            None => (target, default_port?),
        }
    };
    (!host.is_empty()).then(|| (host.to_owned(), port))
}

pub fn response(status: &str, content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

pub const ESTABLISHED: &str = "HTTP/1.1 200 Connection Established\r\n\r\n";

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn forwarded(head: &str) -> (String, u16, String) {
        match parse(head) {
            Head::Forward { host, port, head } => (host, port, head),
            other => panic!("not forwarded: {other:?}"),
        }
    }

    #[test]
    fn parses_connect_targets() {
        assert_eq!(
            parse("CONNECT example.com:443 HTTP/1.1\r\nHost: x\r\n\r\n"),
            Head::Connect {
                host: "example.com".into(),
                port: 443
            }
        );
        assert_eq!(
            parse("CONNECT [2001:db8::1]:8443 HTTP/1.1\r\n\r\n"),
            Head::Connect {
                host: "2001:db8::1".into(),
                port: 8443
            }
        );
    }

    #[test]
    fn stats_and_what_is_refused() {
        assert_eq!(parse("GET /stats HTTP/1.1\r\n\r\n"), Head::Stats);
        assert_eq!(
            parse("CONNECT nonsense HTTP/1.1\r\n\r\n"),
            Head::Unsupported
        );
        assert_eq!(parse("CONNECT :443 HTTP/1.1\r\n\r\n"), Head::Unsupported);
        assert_eq!(parse("GET /other HTTP/1.1\r\n\r\n"), Head::Unsupported);
        assert_eq!(
            parse("GET https://example.com/ HTTP/1.1\r\n\r\n"),
            Head::Unsupported,
            "https goes through CONNECT"
        );
        assert_eq!(parse(""), Head::Unsupported);
    }

    #[test]
    fn absolute_http_requests_are_rewritten_for_the_origin() {
        let (host, port, head) = forwarded(
            "GET http://example.com/a/b?q=1 HTTP/1.1\r\nHost: example.com\r\nProxy-Connection: keep-alive\r\nConnection: keep-alive\r\nAccept: */*\r\n\r\n",
        );
        assert_eq!((host.as_str(), port), ("example.com", 80));
        assert_eq!(
            head,
            "GET /a/b?q=1 HTTP/1.1\r\nHost: example.com\r\nAccept: */*\r\nConnection: close\r\n\r\n"
        );
    }

    #[test]
    fn ports_paths_v6_and_a_missing_host_header() {
        let (host, port, head) = forwarded("POST http://10.0.0.1:8080 HTTP/1.0\r\n\r\n");
        assert_eq!((host.as_str(), port), ("10.0.0.1", 8080));
        assert!(head.starts_with("POST / HTTP/1.0\r\nHost: 10.0.0.1:8080\r\n"));
        let (host, port, head) = forwarded("GET HTTP://[2001:db8::5]?x HTTP/1.1\r\n\r\n");
        assert_eq!((host.as_str(), port), ("2001:db8::5", 80));
        assert!(head.starts_with("GET /?x HTTP/1.1\r\n"));
        let (host, _, head) = forwarded("GET http://user:pw@site.test/#frag HTTP/1.1\r\n\r\n");
        assert_eq!(host, "site.test");
        assert!(head.contains("Host: site.test\r\n"), "{head}");
        assert!(
            !head.contains("user"),
            "credentials in the URL are not passed on"
        );
    }

    #[test]
    fn head_reading_stops_exactly_at_the_blank_line() {
        let mut c = Cursor::new(b"CONNECT a:1 HTTP/1.1\r\n\r\nTUNNEL".to_vec());
        assert!(read_head(&mut c).unwrap().ends_with("\r\n\r\n"));
        let mut rest = String::new();
        c.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "TUNNEL");
    }

    #[test]
    fn oversized_or_truncated_heads_are_errors() {
        assert!(read_head(&mut Cursor::new(vec![b'a'; MAX_HEAD + 10])).is_err());
        assert!(read_head(&mut Cursor::new(b"CONNECT a:1".to_vec())).is_err());
    }

    #[test]
    fn response_has_a_matching_content_length() {
        assert!(response("200 OK", "application/json", "{}").contains("Content-Length: 2\r\n"));
    }
}
