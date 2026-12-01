//! SOCKS5 (RFC 1928) server side, CONNECT only, no authentication. Parsing is generic over
//! `Read` so it is tested without sockets.

use std::io::{self, Read};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

pub const REP_OK: u8 = 0x00;
pub const REP_FAILURE: u8 = 0x01;
pub const REP_UNREACHABLE: u8 = 0x04;
pub const REP_REFUSED: u8 = 0x05;
pub const REP_COMMAND: u8 = 0x07;
pub const REP_ADDRESS: u8 = 0x08;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Addr {
    Ip(IpAddr),
    Domain(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub addr: Addr,
    pub port: u16,
}

fn byte(r: &mut impl Read) -> io::Result<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

/// Read the client greeting; true if it offers "no authentication".
pub fn read_greeting(r: &mut impl Read) -> io::Result<bool> {
    if byte(r)? != 5 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not SOCKS5"));
    }
    let n = byte(r)? as usize;
    let mut methods = vec![0u8; n];
    r.read_exact(&mut methods)?;
    Ok(methods.contains(&0))
}

pub fn method_reply(accepted: bool) -> [u8; 2] {
    [5, if accepted { 0 } else { 0xFF }]
}

/// Read a request. `Err(Ok(code))` is a protocol-level refusal to send back; `Err(Err(e))` is an I/O error.
pub fn read_request(r: &mut impl Read) -> Result<Request, Result<u8, io::Error>> {
    let mut head = [0u8; 4];
    r.read_exact(&mut head).map_err(Err)?;
    if head[0] != 5 {
        return Err(Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not SOCKS5",
        )));
    }
    let addr = match head[3] {
        1 => {
            let mut a = [0u8; 4];
            r.read_exact(&mut a).map_err(Err)?;
            Addr::Ip(IpAddr::V4(Ipv4Addr::from(a)))
        }
        4 => {
            let mut a = [0u8; 16];
            r.read_exact(&mut a).map_err(Err)?;
            Addr::Ip(IpAddr::V6(Ipv6Addr::from(a)))
        }
        3 => {
            let n = byte(r).map_err(Err)? as usize;
            let mut name = vec![0u8; n];
            r.read_exact(&mut name).map_err(Err)?;
            let name = String::from_utf8(name).map_err(|_| Ok(REP_ADDRESS))?;
            Addr::Domain(name)
        }
        _ => return Err(Ok(REP_ADDRESS)),
    };
    let mut port = [0u8; 2];
    r.read_exact(&mut port).map_err(Err)?;
    if head[1] != 1 {
        return Err(Ok(REP_COMMAND));
    }
    Ok(Request {
        addr,
        port: u16::from_be_bytes(port),
    })
}

pub fn reply(code: u8, bound: Option<SocketAddr>) -> Vec<u8> {
    let mut out = vec![5, code, 0];
    match bound {
        Some(SocketAddr::V4(a)) => {
            out.push(1);
            out.extend(a.ip().octets());
            out.extend(a.port().to_be_bytes());
        }
        Some(SocketAddr::V6(a)) => {
            out.push(4);
            out.extend(a.ip().octets());
            out.extend(a.port().to_be_bytes());
        }
        None => out.extend([1, 0, 0, 0, 0, 0, 0]),
    }
    out
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn greeting_offering_no_auth() {
        assert!(read_greeting(&mut Cursor::new([5, 2, 2, 0])).unwrap());
        assert!(!read_greeting(&mut Cursor::new([5, 1, 2])).unwrap());
        assert!(read_greeting(&mut Cursor::new([4, 1, 0])).is_err());
    }

    #[test]
    fn parses_ipv4_ipv6_and_domain_requests() {
        let v4 = read_request(&mut Cursor::new([5, 1, 0, 1, 1, 2, 3, 4, 0x01, 0xBB])).unwrap();
        assert_eq!(
            (v4.addr, v4.port),
            (Addr::Ip("1.2.3.4".parse().unwrap()), 443)
        );
        let mut v6 = vec![5, 1, 0, 4];
        v6.extend("2001:db8::1".parse::<Ipv6Addr>().unwrap().octets());
        v6.extend([0, 80]);
        assert_eq!(read_request(&mut Cursor::new(v6)).unwrap().port, 80);
        let mut d = vec![5, 1, 0, 3, 11];
        d.extend(b"example.com");
        d.extend([0, 80]);
        assert_eq!(
            read_request(&mut Cursor::new(d)).unwrap().addr,
            Addr::Domain("example.com".into())
        );
    }

    #[test]
    fn unsupported_command_and_address_type_get_codes() {
        assert!(matches!(
            read_request(&mut Cursor::new([5, 2, 0, 1, 1, 2, 3, 4, 0, 80])),
            Err(Ok(REP_COMMAND))
        ));
        assert!(matches!(
            read_request(&mut Cursor::new([5, 1, 0, 9, 0, 0])),
            Err(Ok(REP_ADDRESS))
        ));
        assert!(matches!(
            read_request(&mut Cursor::new([5, 1])),
            Err(Err(_))
        ));
    }

    #[test]
    fn reply_layout() {
        assert_eq!(
            reply(REP_OK, Some("1.2.3.4:80".parse().unwrap())),
            [5, 0, 0, 1, 1, 2, 3, 4, 0, 80]
        );
        assert_eq!(reply(REP_FAILURE, None).len(), 10);
    }
}
