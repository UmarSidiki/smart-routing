//! Ping through the adapter.

use etherparse::{Icmpv4Header, Icmpv4Type};
use ipstack::{IpNumber, IpStackUnknownTransport};

/// Answer an IPv4 echo request. (This answers on this computer; relaying it over a link is the
/// next step, so ping can tell whether the internet really answers.)
pub fn answer(unknown: &mut IpStackUnknownTransport) {
    if !unknown.src_addr().is_ipv4() || unknown.ip_protocol() != IpNumber::ICMP {
        return;
    }
    let Ok((header, payload)) = Icmpv4Header::from_slice(unknown.payload()) else {
        return;
    };
    if let Icmpv4Type::EchoRequest(echo) = header.icmp_type {
        let mut reply = Icmpv4Header::new(Icmpv4Type::EchoReply(echo));
        reply.update_checksum(payload);
        let mut bytes = reply.to_bytes().to_vec();
        bytes.extend_from_slice(payload);
        let _ = unknown.send(bytes);
    }
}
