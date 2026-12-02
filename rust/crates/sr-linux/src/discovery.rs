use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::model::Interface;

/// Drivers that only appear for a phone sharing its connection over USB.
const TETHER_DRIVERS: [&str; 4] = ["rndis_host", "cdc_ether", "cdc_ncm", "ipheth"];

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
        || digits_after("rndis")
        || digits_after("ipheth")
        || digits_after("bnep")
        || prefixed("en", "dopsx")
        || name.starts_with("wlan")
        || prefixed("wl", "opsx")
        || name.starts_with("wwan")
        || prefixed("ww", "opsx")
}

/// USB and Bluetooth tethering from a phone, judged by name alone: Android `usb0`/`rndis0`,
/// iPhone `ipheth0`, Bluetooth `bnep0`. The driver and device path are the better evidence.
/// Phones get the standby and cool-down handling; a USB Ethernet dongle does not.
pub fn looks_like_phone(name: &str) -> bool {
    ["usb", "rndis", "ipheth", "bnep"].iter().any(|p| {
        name.strip_prefix(p)
            .is_some_and(|r| r.chars().next().is_some_and(|c| c.is_ascii_digit()))
    })
}

fn is_tether_driver(driver: &str) -> bool {
    TETHER_DRIVERS
        .iter()
        .any(|d| driver == *d || driver.starts_with(&format!("{d}.")))
}

/// What sysfs says about one adapter, separate from the name so tests can use fixtures.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sysfs {
    pub wireless: bool,
    pub driver: Option<String>,
    pub devtype: Option<String>,
    pub device_path: Option<String>,
    pub product: Option<String>,
}

impl Sysfs {
    pub fn parse(
        uevent: &str,
        driver: Option<&str>,
        device_path: Option<&str>,
        product: Option<&str>,
        wireless: bool,
    ) -> Self {
        let clean = |s: Option<&str>| {
            s.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        Self {
            wireless,
            driver: clean(driver),
            devtype: clean(uevent.lines().find_map(|l| l.strip_prefix("DEVTYPE="))),
            device_path: clean(device_path),
            product: clean(product),
        }
    }

    /// A phone tether: a tether-only driver, or a USB device whose name follows the phone rules.
    pub fn is_phone(&self, name: &str) -> bool {
        if looks_like_phone(name) {
            return true;
        }
        if let Some(driver) = &self.driver {
            if is_tether_driver(driver) {
                return true;
            }
        }
        self.devtype.as_deref() == Some("wwan")
    }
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

/// Build interface records from `ip -j link`, `ip -j addr`, gateway lookups and sysfs facts.
pub fn interfaces_from(
    links: &Value,
    addrs: &Value,
    gateway_of: &dyn Fn(&str) -> Option<String>,
    gateway6_of: &dyn Fn(&str) -> Option<String>,
    sysfs_of: &dyn Fn(&str) -> Sysfs,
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
            let sysfs = sysfs_of(&name);
            let phone = sysfs.is_phone(&name);
            Some(Interface {
                ipv4: addrs_of(addrs, &name, "inet"),
                ipv6: addrs_of(addrs, &name, "inet6"),
                gateway: gateway_of(&name),
                gateway6: gateway6_of(&name),
                candidate: is_candidate(&name) || phone,
                tun: name.starts_with("tun") || kind_tun,
                wireless: sysfs.wireless,
                phone,
                product: sysfs.product,
                state,
                name,
            })
        })
        .collect()
}

fn read_text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// The USB product name, found by walking up from the interface's device directory.
fn product_name(device: &Path) -> Option<String> {
    let mut dir = device.parent()?;
    for _ in 0..4 {
        if let Some(text) = read_text(&dir.join("product")) {
            let name = text.trim();
            if !name.is_empty() {
                return Some(name.to_owned());
            }
        }
        dir = dir.parent()?;
    }
    None
}

/// Whether sysfs calls this adapter a phone tether. Used by network identity.
pub fn phone_by_sysfs(name: &str) -> bool {
    let info = sysfs_info(name);
    info.is_phone(name)
}

fn sysfs_info(name: &str) -> Sysfs {
    let base = Path::new("/sys/class/net").join(name);
    let wireless = base.join("wireless").exists() || base.join("phy80211").exists();
    let uevent = read_text(&base.join("device/uevent")).unwrap_or_default();
    let driver = fs::read_link(base.join("device/driver"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    let device = fs::canonicalize(base.join("device")).ok();
    let product = device.as_deref().and_then(product_name);
    let device_text = device.map(|p| p.to_string_lossy().into_owned());
    Sysfs::parse(
        &uevent,
        driver.as_deref(),
        device_text.as_deref(),
        product.as_deref(),
        wireless,
    )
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
    interfaces_from(
        &links,
        &addrs,
        &|n| pick_gateway(&ip_json(&["-4", "route", "show", "default", "dev", n])),
        &|n| pick_gateway(&ip_json(&["-6", "route", "show", "default", "dev", n])),
        &sysfs_info,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn no_sysfs(_: &str) -> Sysfs {
        Sysfs::default()
    }

    #[test]
    fn phones_are_told_apart_from_dongles_by_name() {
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
            "eth0", "usb0", "rndis0", "ipheth0", "bnep0", "eno1", "enp3s0", "wlan0", "wlp2s0",
            "wwan0", "wwp0s1",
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
        let got = interfaces_from(
            &links,
            &addrs,
            &|n| (n == "eno1").then(|| "192.168.1.1".into()),
            &|n| (n == "eno1").then(|| "fe80::1".into()),
            &no_sysfs,
        );
        assert_eq!(got[0].ipv4, ["192.168.1.5"]);
        assert_eq!(got[0].ipv6, ["2001:db8::5"]);
        assert_eq!(got[0].gateway.as_deref(), Some("192.168.1.1"));
        assert_eq!(got[0].gateway6.as_deref(), Some("fe80::1"));
        assert_eq!(got[1].state, "UP");
        assert!(got[2].tun && !got[2].candidate);
    }

    #[test]
    fn sysfs_driver_and_usb_product_mark_a_tether() {
        let links = json!([
            {"ifname": "enp0s20u1", "operstate": "UP", "flags": ["UP"]},
            {"ifname": "enx0011", "operstate": "UP", "flags": ["UP"]},
            {"ifname": "wlp2s0", "operstate": "UP", "flags": ["UP"]}
        ]);
        let addrs = json!([]);
        let got = interfaces_from(
            &links,
            &addrs,
            &|_| Some("10.0.0.1".into()),
            &|_| None,
            &|n| match n {
                "enp0s20u1" => Sysfs::parse(
                    "DEVTYPE=usb_interface\n",
                    Some("cdc_ether"),
                    Some("/sys/devices/pci0/usb1/1-1/1-1:1.0"),
                    Some("My phone"),
                    false,
                ),
                "enx0011" => Sysfs::parse(
                    "DEVTYPE=usb_interface\n",
                    Some("ax88179_178a"),
                    Some("/sys/devices/pci0/usb2/2-1/2-1:1.0"),
                    Some("USB 10/100/1000 LAN"),
                    false,
                ),
                "wlp2s0" => Sysfs {
                    wireless: true,
                    ..Sysfs::default()
                },
                _ => Sysfs::default(),
            },
        );
        assert!(got[0].phone && got[0].candidate, "tether driver wins");
        assert_eq!(got[0].product.as_deref(), Some("My phone"));
        assert!(!got[1].phone, "a USB Ethernet dongle is not a phone");
        assert!(got[1].candidate);
        assert!(got[2].wireless && !got[2].phone);
    }

    #[test]
    fn a_phone_named_adapter_is_a_candidate_even_with_empty_sysfs() {
        let links = json!([
            {"ifname": "rndis0", "operstate": "UP", "flags": ["UP"]},
            {"ifname": "ipheth0", "operstate": "UP", "flags": ["UP"]}
        ]);
        let got = interfaces_from(
            &links,
            &json!([]),
            &|_| Some("10.0.0.1".into()),
            &|_| None,
            &no_sysfs,
        );
        assert!(got.iter().all(|i| i.phone && i.candidate));
    }

    #[test]
    fn tether_driver_names_with_a_suffix_also_count() {
        let s = Sysfs::parse("", Some("rndis_host.0"), None, None, false);
        assert!(s.is_phone("enp0s20u1"));
        let s = Sysfs::parse("", Some("ax88179_178a"), None, None, false);
        assert!(!s.is_phone("enx0011"));
    }
}
