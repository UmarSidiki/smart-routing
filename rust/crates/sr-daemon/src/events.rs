//! Network-change events from `ip monitor` (a child process, so no unsafe netlink code).

use sr_linux::discovery::is_candidate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Link,
    Addr,
    Route,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: Kind,
    pub name: String,
}

pub const MONITOR_ARGS: [&str; 5] = ["-4", "monitor", "link", "address", "route"];

fn wanted(name: &str) -> bool {
    is_candidate(name) || name.starts_with("tun")
}

/// Turn one `ip monitor` line into an event worth waking up for. Our own route (metric `own_metric`)
/// is ignored, otherwise every change the daemon makes would wake it again.
pub fn parse_line(line: &str, own_metric: u32) -> Option<Event> {
    let l = line.trim().trim_start_matches("Deleted").trim();
    let words: Vec<&str> = l.split_whitespace().collect();
    if words.first() == Some(&"default") {
        let own = words
            .windows(2)
            .any(|w| w[0] == "metric" && w[1] == own_metric.to_string());
        return (!own).then(|| Event {
            kind: Kind::Route,
            name: String::new(),
        });
    }
    // "3: wlan0: <FLAGS> ..." (link) or "3: wlan0 inet 1.2.3.4/24 ..." (address)
    let name = words.get(1)?.trim_end_matches(':');
    if !words.first()?.ends_with(':') || !wanted(name) {
        return None;
    }
    let kind = if words.get(1)?.ends_with(':') {
        Kind::Link
    } else if words.get(2) == Some(&"inet") {
        Kind::Addr
    } else {
        return None;
    };
    Some(Event {
        kind,
        name: name.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_address_and_route_lines() {
        let link = parse_line(
            "3: wlan0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 state UP",
            10,
        )
        .unwrap();
        assert_eq!((link.kind, link.name.as_str()), (Kind::Link, "wlan0"));
        let addr = parse_line(
            "Deleted 3: wlan0    inet 192.168.1.5/24 brd 192.168.1.255 scope global wlan0",
            10,
        )
        .unwrap();
        assert_eq!(addr.kind, Kind::Addr);
        assert_eq!(
            parse_line("default via 192.168.1.1 dev wlan0 metric 600", 10)
                .unwrap()
                .kind,
            Kind::Route
        );
    }

    #[test]
    fn ignores_own_route_and_noise() {
        assert_eq!(
            parse_line("default via 1.1.1.1 dev eno1 metric 10", 10),
            None
        );
        assert_eq!(parse_line("5: docker0: <NO-CARRIER> mtu 1500", 10), None);
        assert_eq!(parse_line("7: veth1    inet 172.17.0.1/16", 10), None);
        assert_eq!(parse_line("", 10), None);
    }
}
