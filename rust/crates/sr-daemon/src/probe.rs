use std::net::SocketAddr;
use std::time::Duration;

use sr_core::family::Family;
use sr_platform::Pinned;

pub const PROBE_TIMEOUT: Duration = Duration::from_secs(4);

/// Anycast targets per family; a link is up if any answers.
pub fn targets(family: Family) -> &'static [&'static str] {
    match family {
        Family::V4 => &["1.1.1.1:443", "8.8.8.8:443"],
        Family::V6 => &["[2606:4700:4700::1111]:443", "[2001:4860:4860::8888]:443"],
    }
}

/// True when any target for the family answers through `link`, which tests that link and not
/// whatever the routing table prefers.
pub fn link_has_internet(pinned: &Pinned, link: &str, family: Family) -> bool {
    targets(family).iter().any(|t| {
        t.parse::<SocketAddr>()
            .is_ok_and(|addr| pinned.dial(link, addr, PROBE_TIMEOUT).is_ok())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_parse_as_socket_addresses() {
        for f in Family::ALL {
            for t in targets(f) {
                assert!(t.parse::<SocketAddr>().is_ok(), "{t}");
            }
        }
    }
}
