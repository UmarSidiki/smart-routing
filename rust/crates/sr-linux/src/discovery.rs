use std::process::Command;

use serde_json::Value;

use crate::model::Interface;

/// Real connections only: ethernet, usb, bluetooth-nap, wifi and modems; not docker, bridges or veth.
pub fn is_candidate(name: &str) -> bool {
    let digits_after = |p: &str| {
        name.strip_prefix(p)
            .is_some_and(|r| r.chars().next().is_some_and(|c| c.is_ascii_digit()))
    };
    let prefixed = |p: &str, set: &str| {
        name.strip_prefix(p)
            .and_then(|r| r.chars().next())
            .is_some_and(|c| set.contains(c))
    };
    digits_after("eth")
        || digits_after("usb")
        || digits_after("bnep")
        || prefixed("en", "dopsx")
        || name.starts_with("wlan")
        || prefixed("wl", "opsx")
        || name.starts_with("wwan")
        || prefixed("ww", "opsx")
}

/// USB and Bluetooth tethering from a phone: Android `usb0`/`rndis0`, iPhone `ipheth0`, Bluetooth `bnep0`.
/// Phones get the standby and cool-down handling; a USB Ethernet dongle (`enx…`) does not.
pub fn looks_like_phone(name: &str) -> bool {
    ["usb", "rndis", "ipheth", "bnep"].iter().any(|p| {
        name.strip_prefix(p)
            .is_some_and(|r| r.chars().next().is_some_and(|c| c.is_ascii_digit()))
    })
}

/// The gateway of an adapter's own default route: lowest metric, ignoring multipath routes whose
/// first `via` can belong to another adapter.
pub fn pick_gateway(routes: &Value) -> Option<String> {
    routes
        .as_array()?
        .iter()
        .filter(|r| r.get("nexthops").is_none())
        .filter_map(|r| {
            Some((
                r.get("metric").and_then(Value::as_u64).unwrap_or(0),
                r.get("gateway")?.as_str()?,
            ))
        })
        .min_by_key(|(m, _)| *m)
        .map(|(_, g)| g.to_owned())
}

fn addrs_of(addr_json: &Value, name: &str, family: &str) -> Vec<String> {
    addr_json
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a.get("ifname").and_then(Value::as_str) == Some(name))
        .flat_map(|a| {
            a.get("addr_info")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .filter(|i| i.get("family").and_then(Value::as_str) == Some(family))
        .filter(|i| i.get("scope").and_then(Value::as_str) != Some("link"))
        .filter_map(|i| i.get("local").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

/// Build interface records from `ip -j link`, `ip -j addr`, and a per-interface gateway lookup.
pub fn interfaces_from(
    links: &Value,
    addrs: &Value,
    gateway_of: &dyn Fn(&str) -> Option<String>,
) -> Vec<Interface> {
    links
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            let name = l.get("ifname")?.as_str()?.to_owned();
            let mut state = l
                .get("operstate")
                .and_then(Value::as_str)
                .unwrap_or("UNKNOWN")
                .to_owned();
            let up_flag = l
                .get("flags")
                .and_then(Value::as_array)
                .is_some_and(|f| f.iter().any(|x| x == "UP"));
            if up_flag && state == "UNKNOWN" {
                state = "UP".into();
            }
            let kind_tun = l.pointer("/linkinfo/info_kind").and_then(Value::as_str) == Some("tun");
            Some(Interface {
                ipv4: addrs_of(addrs, &name, "inet"),
                ipv6: addrs_of(addrs, &name, "inet6"),
                gateway: gateway_of(&name),
                candidate: is_candidate(&name),
                tun: name.starts_with("tun") || kind_tun,
                state,
                name,
            })
        })
        .collect()
}

fn ip_json(args: &[&str]) -> Value {
    Command::new("ip")
        .arg("-j")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice(&o.stdout).ok())
        .unwrap_or(Value::Null)
}

/// Look at the host right now.
pub fn snapshot() -> Vec<Interface> {
    let links = ip_json(&["link", "show"]);
    let addrs = ip_json(&["addr", "show"]);
    interfaces_from(&links, &addrs, &|n| {
        pick_gateway(&ip_json(&["-4", "route", "show", "default", "dev", n]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn phones_are_told_apart_from_dongles() {
        for yes in ["usb0", "rndis0", "ipheth1", "bnep0"] {
            assert!(looks_like_phone(yes), "{yes}");
        }
        for no in ["eth0", "enx0011", "wlan0", "usbnet", "docker0"] {
            assert!(!looks_like_phone(no), "{no}");
        }
    }

    #[test]
    fn candidate_names_are_real_connections_only() {
        for ok in [
            "eth0", "usb0", "bnep0", "eno1", "enp3s0", "wlan0", "wlp2s0", "wwan0", "wwp0s1",
        ] {
            assert!(is_candidate(ok), "{ok}");
        }
        for no in [
            "lo",
            "docker0",
            "br-1",
            "veth12",
            "tun0",
            "ethx",
            "virbr0",
            "enx"[..2].as_ref(),
        ] {
            assert!(!is_candidate(no), "{no}");
        }
    }

    #[test]
    fn gateway_ignores_multipath_and_prefers_lowest_metric() {
        let routes = json!([
            {"gateway": "10.0.0.9", "metric": 600},
            {"gateway": "10.0.0.1", "metric": 100},
            {"dst": "default", "metric": 10, "nexthops": [{"gateway": "1.1.1.1"}], "gateway": "1.1.1.1"}
        ]);
        assert_eq!(pick_gateway(&routes).as_deref(), Some("10.0.0.1"));
        assert_eq!(pick_gateway(&json!([])), None);
    }

    #[test]
    fn builds_interfaces_from_ip_json() {
        let links = json!([
            {"ifname": "eno1", "operstate": "UP", "flags": ["UP"]},
            {"ifname": "wlan0", "operstate": "UNKNOWN", "flags": ["UP"]},
            {"ifname": "tun0", "operstate": "UNKNOWN", "flags": ["UP"], "linkinfo": {"info_kind": "tun"}}
        ]);
        let addrs = json!([
            {"ifname": "eno1", "addr_info": [
                {"family": "inet", "local": "192.168.1.5", "scope": "global"},
                {"family": "inet6", "local": "fe80::1", "scope": "link"},
                {"family": "inet6", "local": "2001:db8::5", "scope": "global"}]}
        ]);
        let got = interfaces_from(&links, &addrs, &|n| {
            (n == "eno1").then(|| "192.168.1.1".into())
        });
        assert_eq!(got[0].ipv4, ["192.168.1.5"]);
        assert_eq!(got[0].ipv6, ["2001:db8::5"]);
        assert_eq!(got[0].gateway.as_deref(), Some("192.168.1.1"));
        assert_eq!(got[1].state, "UP");
        assert!(got[2].tun && !got[2].candidate);
    }
}
