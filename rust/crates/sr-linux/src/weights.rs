use std::collections::HashMap;

/// Valid Linux interface name: 1-15 chars, no slash or whitespace.
pub fn valid_iface(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 15
        && !name.contains(|c: char| c == '/' || c.is_whitespace() || c == ':')
}

/// Parse `/etc/smart-multipath.weights`: `iface weight` per line, `#` comments, 0 = off.
pub fn parse(text: &str) -> HashMap<String, u32> {
    text.lines()
        .filter_map(|raw| {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let mut parts = line.split_whitespace();
            let (iface, w) = (parts.next()?, parts.next()?);
            Some((iface.to_owned(), w.parse::<u32>().ok()?)).filter(|(i, _)| valid_iface(i))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_weights_and_skips_junk() {
        let w = parse("# c\neno1 3\nwlan0 0\n\nbad\nx/y 2\nwwan0 nope\n");
        assert_eq!(w.get("eno1"), Some(&3));
        assert_eq!(w.get("wlan0"), Some(&0));
        assert_eq!(w.len(), 2);
    }
}
