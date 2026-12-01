//! The HTTP side of the proxy port: `CONNECT host:port` tunnels (what browsers and `https_proxy`
//! send) and `GET /stats` for live numbers. Plain forwarded HTTP is refused rather than half-done.

use std::io::{self, Read};

const MAX_HEAD: usize = 8 << 10;

#[derive(Debug, PartialEq, Eq)]
pub enum Head {
    Connect { host: String, port: u16 },
    Stats,
    Unsupported,
}

/// Read up to the blank line that ends the request head (one byte at a time: nothing past the
/// head may be consumed, since tunnel data can follow immediately).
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
    match (parts.next(), parts.next()) {
        (Some("CONNECT"), Some(target)) => {
            split_target(target).map_or(Head::Unsupported, |(host, port)| Head::Connect {
                host,
                port,
            })
        }
        (Some("GET"), Some("/stats")) => Head::Stats,
        _ => Head::Unsupported,
    }
}

/// `host:port`, `[v6]:port`.
fn split_target(target: &str) -> Option<(String, u16)> {
    let (host, port) = target.rsplit_once(':')?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    (!host.is_empty()).then_some(())?;
    Some((host.to_owned(), port.parse().ok()?))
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
    fn stats_and_everything_else() {
        assert_eq!(parse("GET /stats HTTP/1.1\r\n\r\n"), Head::Stats);
        assert_eq!(
            parse("GET http://example.com/ HTTP/1.1\r\n\r\n"),
            Head::Unsupported
        );
        assert_eq!(
            parse("CONNECT nonsense HTTP/1.1\r\n\r\n"),
            Head::Unsupported
        );
        assert_eq!(parse("CONNECT :443 HTTP/1.1\r\n\r\n"), Head::Unsupported);
        assert_eq!(parse(""), Head::Unsupported);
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
