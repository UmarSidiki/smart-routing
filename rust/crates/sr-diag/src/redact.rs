//! Mask IPv4, IPv6 and MAC addresses so a report can be shared publicly.

fn is_ipv4(t: &str) -> bool {
    let parts: Vec<&str> = t.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

fn is_mac(t: &str) -> bool {
    let parts: Vec<&str> = t.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn is_ipv6(t: &str) -> bool {
    t.matches(':').count() >= 2
        && t.contains(|c: char| c.is_ascii_hexdigit())
        && t.bytes().all(|b| b.is_ascii_hexdigit() || b == b':')
        && !t.bytes().all(|b| b.is_ascii_digit() || b == b':')
}

/// Token = run of address characters; classify each and mask the sensitive ones.
pub fn scrub(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut token = String::new();
    let flush = |token: &mut String, out: &mut String| {
        let t = token.trim_end_matches([':', '.']);
        let tail = &token[t.len()..];
        if is_mac(t) {
            out.push_str("xx:xx:xx:xx:xx:xx");
        } else if is_ipv4(t) {
            out.push_str("x.x.x.x");
        } else if is_ipv6(t) {
            out.push_str("[ipv6]");
        } else {
            out.push_str(t);
        }
        out.push_str(tail);
        token.clear();
    };
    for c in text.chars() {
        if c.is_ascii_hexdigit() || c == ':' || c == '.' {
            token.push(c);
        } else {
            flush(&mut token, &mut out);
            out.push(c);
        }
    }
    flush(&mut token, &mut out);
    out
}
