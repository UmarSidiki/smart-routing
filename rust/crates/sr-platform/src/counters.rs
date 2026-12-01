use std::fs;

/// Cumulative (rx, tx) bytes of a link from sysfs, or `None` if it cannot be read.
pub fn read(name: &str, _index: u32) -> Option<(u64, u64)> {
    let stat = |f: &str| {
        fs::read_to_string(format!("/sys/class/net/{name}/statistics/{f}"))
            .ok()?
            .trim()
            .parse()
            .ok()
    };
    Some((stat("rx_bytes")?, stat("tx_bytes")?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn loopback_counters_exist_and_missing_links_do_not() {
        assert!(super::read("lo", 1).is_some());
        assert!(super::read("srnone0", 0).is_none());
    }
}
