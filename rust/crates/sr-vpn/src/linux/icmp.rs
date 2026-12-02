//! Ping through the adapter. Each echo request is sent out a real link, pinned to it, and the app
//! gets a reply only when the internet really answers, so `ping` keeps telling the truth.

use std::io;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

use etherparse::{IcmpEchoHeader, Icmpv4Header, Icmpv4Type, Icmpv6Header, Icmpv6Type};
use ipstack::{IpNumber, IpStackUnknownTransport};
use sr_core::family::Family;

use super::lock;
use crate::Options;

const TIMEOUT: Duration = Duration::from_secs(2);

/// An app's echo request: its id, sequence number and data.
struct Echo {
    v6: bool,
    id: u16,
    seq: u16,
    data: Vec<u8>,
}

fn echo_request(unknown: &IpStackUnknownTransport) -> Option<Echo> {
    let (v6, echo, data) = match unknown.ip_protocol() {
        IpNumber::ICMP if unknown.dst_addr().is_ipv4() => {
            let (h, data) = Icmpv4Header::from_slice(unknown.payload()).ok()?;
            match h.icmp_type {
                Icmpv4Type::EchoRequest(e) => (false, e, data),
                _ => return None,
            }
        }
        IpNumber::IPV6_ICMP if unknown.dst_addr().is_ipv6() => {
            let (h, data) = Icmpv6Header::from_slice(unknown.payload()).ok()?;
            match h.icmp_type {
                Icmpv6Type::EchoRequest(e) => (true, e, data),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(Echo {
        v6,
        id: echo.id,
        seq: echo.seq,
        data: data.to_vec(),
    })
}

/// Send the app's ping out a link and answer it only if the reply comes back.
pub fn relay(unknown: IpStackUnknownTransport, options: Arc<Options>) {
    let Some(echo) = echo_request(&unknown) else {
        return;
    };
    tokio::spawn(async move {
        let target = unknown.dst_addr();
        let Some(index) = pick(&options, target) else {
            return;
        };
        let data = echo.data.clone();
        let seq = echo.seq;
        let answered = tokio::task::spawn_blocking(move || ping(index, target, seq, &data)).await;
        if !matches!(answered, Ok(Ok(true))) {
            // No reply: the app times out, as it would without Smart Routing.
            return;
        }
        if let Some(bytes) = reply(&echo, target, unknown.src_addr()) {
            let _ = unknown.send(bytes);
        }
    });
}

/// A link with an adapter of its own for this family, chosen like any new flow.
fn pick(options: &Options, target: IpAddr) -> Option<u32> {
    let family = Family::of(&target);
    let mut skip = Vec::new();
    loop {
        let (slot, link) = {
            let mut sched = lock(&options.scheduler);
            let lease = sched.acquire(family, &skip, None)?;
            let link = sched.slot_name(lease.slot);
            sched.release(lease);
            (lease.slot, link?)
        };
        if let Some(index) = (options.index_of)(&link) {
            return Some(index);
        }
        skip.push(slot);
    }
}

/// One echo request out of the adapter with this index; true when its reply arrives in time.
fn ping(index: u32, target: IpAddr, seq: u16, data: &[u8]) -> io::Result<bool> {
    use socket2::{Domain, Protocol, Socket, Type};
    let (domain, proto) = if target.is_ipv4() {
        (Domain::IPV4, Protocol::ICMPV4)
    } else {
        (Domain::IPV6, Protocol::ICMPV6)
    };
    // A ping socket where the system allows one; the service may always use a raw socket.
    let (socket, raw) = match Socket::new(domain, Type::DGRAM, Some(proto)) {
        Ok(s) => (s, false),
        Err(_) => (Socket::new(domain, Type::RAW, Some(proto))?, true),
    };
    let index = NonZeroU32::new(index);
    if target.is_ipv4() {
        socket.bind_device_by_index_v4(index)?;
    } else {
        socket.bind_device_by_index_v6(index)?;
    }
    let socket: UdpSocket = socket.into();
    socket.set_read_timeout(Some(TIMEOUT))?;
    // A ping socket puts its own id in; a raw socket keeps this one, which tells replies apart.
    let id = (std::process::id() as u16) ^ seq;
    let echo = IcmpEchoHeader { id, seq };
    let header = if target.is_ipv4() {
        Icmpv4Header::with_checksum(Icmpv4Type::EchoRequest(echo), data)
            .to_bytes()
            .to_vec()
    } else {
        // The kernel fills in the ICMPv6 checksum for both kinds of socket.
        Icmpv6Header::new(Icmpv6Type::EchoRequest(echo))
            .to_bytes()
            .to_vec()
    };
    socket.send_to(
        &[header.as_slice(), data].concat(),
        SocketAddr::new(target, 0),
    )?;
    let deadline = Instant::now() + TIMEOUT;
    let mut buf = vec![0u8; 65_536];
    while Instant::now() < deadline {
        let (n, from) = match socket.recv_from(&mut buf) {
            Ok(got) => got,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(false);
            }
            Err(e) => return Err(e),
        };
        if from.ip() != target {
            continue;
        }
        let mut icmp = &buf[..n];
        if raw && target.is_ipv4() {
            // A raw IPv4 socket hands over the IP header too.
            let header_len = usize::from(icmp.first().copied().unwrap_or(0) & 0x0f) * 4;
            icmp = icmp.get(header_len..).unwrap_or_default();
        }
        if is_reply(icmp, target.is_ipv4(), id, seq, raw) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_reply(icmp: &[u8], v4: bool, id: u16, seq: u16, check_id: bool) -> bool {
    let echo = if v4 {
        match Icmpv4Header::from_slice(icmp) {
            Ok((h, _)) => match h.icmp_type {
                Icmpv4Type::EchoReply(e) => e,
                _ => return false,
            },
            Err(_) => return false,
        }
    } else {
        match Icmpv6Header::from_slice(icmp) {
            Ok((h, _)) => match h.icmp_type {
                Icmpv6Type::EchoReply(e) => e,
                _ => return false,
            },
            Err(_) => return false,
        }
    };
    echo.seq == seq && (!check_id || echo.id == id)
}

/// The echo reply the app expects: its own id, sequence number and data, from the address it
/// pinged.
fn reply(echo: &Echo, from: IpAddr, to: IpAddr) -> Option<Vec<u8>> {
    let e = IcmpEchoHeader {
        id: echo.id,
        seq: echo.seq,
    };
    let header = if echo.v6 {
        let (IpAddr::V6(src), IpAddr::V6(dst)) = (from, to) else {
            return None;
        };
        Icmpv6Header::with_checksum(
            Icmpv6Type::EchoReply(e),
            src.octets(),
            dst.octets(),
            &echo.data,
        )
        .ok()?
        .to_bytes()
        .to_vec()
    } else {
        Icmpv4Header::with_checksum(Icmpv4Type::EchoReply(e), &echo.data)
            .to_bytes()
            .to_vec()
    };
    Some([header, echo.data.clone()].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_keeps_the_apps_id_sequence_and_data_with_a_valid_checksum() {
        let echo = Echo {
            v6: false,
            id: 7,
            seq: 3,
            data: b"ping data".to_vec(),
        };
        let bytes = reply(
            &echo,
            "1.1.1.1".parse().unwrap(),
            "198.18.0.1".parse().unwrap(),
        )
        .unwrap();
        let (h, data) = Icmpv4Header::from_slice(&bytes).unwrap();
        assert_eq!(data, b"ping data");
        assert!(matches!(h.icmp_type, Icmpv4Type::EchoReply(e) if e.id == 7 && e.seq == 3));
        assert_eq!(
            h.checksum,
            Icmpv4Header::with_checksum(h.icmp_type.clone(), data).checksum
        );
    }

    #[test]
    fn only_a_matching_echo_reply_counts() {
        let reply_for = |id, seq| {
            let e = IcmpEchoHeader { id, seq };
            Icmpv4Header::with_checksum(Icmpv4Type::EchoReply(e), &[])
                .to_bytes()
                .to_vec()
        };
        assert!(is_reply(&reply_for(5, 9), true, 5, 9, true));
        assert!(
            !is_reply(&reply_for(5, 8), true, 5, 9, true),
            "other sequence"
        );
        assert!(
            !is_reply(&reply_for(4, 9), true, 5, 9, true),
            "another program's raw reply"
        );
        assert!(
            is_reply(&reply_for(4, 9), true, 5, 9, false),
            "a ping socket rewrites the id"
        );
    }
}
