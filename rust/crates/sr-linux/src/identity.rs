//! A connection's identity is its network, not its adapter: the Wi-Fi or wired profile name from
//! NetworkManager, a USB phone's serial number, and only then the adapter name. Settings follow
//! the network, so "My phone" and its data allowance stay with the phone when the hotspot's subnet
//! changes, and a Wi-Fi name keeps its share when the adapter is renamed.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Settings keys by adapter. A serial shared by two devices is ignored (it cannot identify one).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// Adapter -> NetworkManager connection name.
    pub networks: HashMap<String, String>,
    /// Adapter -> (USB serial, how many adapters share it).
    pub serials: HashMap<String, (String, usize)>,
}

impl Identity {
    /// The key settings are stored under, if one can be found.
    pub fn key(&self, adapter: &str) -> Option<String> {
        if let Some((serial, 1)) = self.serials.get(adapter) {
            return Some(format!("usb:{serial}"));
        }
        self.networks
            .get(adapter)
            .filter(|n| !n.is_empty() && n.as_str() != "--")
            .cloned()
    }
}

/// Split a NetworkManager terse line on `:` while honouring backslash escapes.
pub fn split_escaped(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            ':' => out.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    out.push(current);
    out
}

/// Parse `nmcli -t -f DEVICE,CONNECTION dev`, one `device:connection` per line.
pub fn parse_nmcli(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let fields = split_escaped(line);
            let device = fields.first()?.trim();
            let connection = fields.get(1)?.trim();
            (!device.is_empty() && !connection.is_empty() && connection != "--")
                .then(|| (device.to_owned(), connection.to_owned()))
        })
        .collect()
}

/// A NetworkManager connection profile the proxy can be trusted on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedNetwork {
    pub name: String,
    pub kind: String,
    pub device: String,
    /// The profile is connected right now.
    pub active: bool,
}

/// Parse `nmcli -t -f NAME,TYPE,DEVICE connection show`.
pub fn parse_saved_networks(text: &str) -> Vec<SavedNetwork> {
    text.lines()
        .filter_map(|line| {
            let fields = split_escaped(line);
            let name = fields.first()?.trim();
            let kind = fields.get(1)?.trim();
            let device = fields.get(2).map_or("", |d| d.trim());
            if name.is_empty() || !matches!(kind, "802-11-wireless" | "802-3-ethernet" | "gsm") {
                return None;
            }
            Some(SavedNetwork {
                name: name.to_owned(),
                kind: (*kind).to_owned(),
                device: device.to_owned(),
                active: !device.is_empty(),
            })
        })
        .collect()
}

/// The saved Wi-Fi, wired and mobile profiles on this machine, so the proxy can be tied to a
/// network by name instead of typing it.
pub fn saved_networks() -> Vec<SavedNetwork> {
    let text = Command::new("nmcli")
        .args(["-t", "-f", "NAME,TYPE,DEVICE", "connection", "show"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    parse_saved_networks(&text)
}

/// Build the identity from nmcli text and two lookups, so tests need no host.
pub fn from_parts(
    nmcli: &str,
    serial_of: &dyn Fn(&str) -> Option<String>,
    phone_of: &dyn Fn(&str) -> bool,
) -> Identity {
    let networks = parse_nmcli(nmcli);
    let mut serials: HashMap<String, String> = HashMap::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut devices: Vec<String> = networks.keys().cloned().collect();
    // A phone that NetworkManager names but does not list still needs its serial checked.
    for line in nmcli.lines() {
        if let Some(device) = split_escaped(line).first().map(|d| d.trim().to_owned()) {
            if !device.is_empty() && !devices.contains(&device) {
                devices.push(device);
            }
        }
    }
    for device in devices {
        if !phone_of(&device) {
            continue;
        }
        if let Some(serial) = serial_of(&device).filter(|s| !s.is_empty()) {
            *counts.entry(serial.clone()).or_default() += 1;
            serials.insert(device, serial);
        }
    }
    Identity {
        networks,
        serials: serials
            .into_iter()
            .map(|(device, serial)| {
                let count = counts.get(&serial).copied().unwrap_or(1);
                (device, (serial, count))
            })
            .collect(),
    }
}

fn read_text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn usb_serial(adapter: &str) -> Option<String> {
    let device = fs::canonicalize(Path::new("/sys/class/net").join(adapter).join("device")).ok()?;
    let mut dir = device.as_path();
    for _ in 0..4 {
        if let Some(text) = read_text(&dir.join("serial")) {
            let serial = text.trim();
            if !serial.is_empty() {
                return Some(serial.to_owned());
            }
        }
        dir = dir.parent()?;
    }
    None
}

/// Read the host right now.
pub fn snapshot() -> Identity {
    let text = Command::new("nmcli")
        .args(["-t", "-f", "DEVICE,CONNECTION", "dev"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    from_parts(&text, &usb_serial, &crate::discovery::phone_by_sysfs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NM: &str = "wlan0:Home-5G\neth0:Wired connection 1\nusb0:Wired connection 2\n";

    fn serial(adapter: &str) -> Option<String> {
        (adapter == "usb0").then(|| "ABC123".to_owned())
    }

    fn phone(adapter: &str) -> bool {
        adapter == "usb0"
    }

    #[test]
    fn network_name_wins_then_the_serial_then_the_adapter() {
        let id = from_parts(NM, &serial, &phone);
        assert_eq!(id.key("wlan0").as_deref(), Some("Home-5G"));
        assert_eq!(id.key("eth0").as_deref(), Some("Wired connection 1"));
        assert_eq!(id.key("usb0").as_deref(), Some("usb:ABC123"));
        assert_eq!(id.key("wwan0"), None, "falls back to the adapter name");
    }

    #[test]
    fn a_serial_shared_by_two_devices_cannot_identify_one() {
        let nm = "usb0:Phone\nipheth0:Phone\n";
        let serial = |_: &str| Some("SHARED".to_owned());
        let phone = |_: &str| true;
        let id = from_parts(nm, &serial, &phone);
        assert_eq!(id.key("usb0").as_deref(), Some("Phone"));
        assert_eq!(id.key("ipheth0").as_deref(), Some("Phone"));
    }

    #[test]
    fn escaped_colons_stay_in_the_network_name() {
        let id = from_parts("wlan0:Cafe\\:Guest\n", &|_| None, &|_| false);
        assert_eq!(id.key("wlan0").as_deref(), Some("Cafe:Guest"));
    }

    #[test]
    fn saved_profiles_keep_their_names_and_active_state() {
        let text = "stormfiber Digi 5G:802-11-wireless:wlan0\nWired connection 2:802-3-ethernet:\nPhone:gsm:\nlo:loopback:lo\n";
        let saved = parse_saved_networks(text);
        assert_eq!(saved.len(), 3);
        assert_eq!(saved[0].name, "stormfiber Digi 5G");
        assert!(saved[0].active);
        assert!(!saved[1].active);
        assert_eq!(saved[2].kind, "gsm");
    }

    #[test]
    fn disconnected_devices_are_skipped() {
        assert!(parse_nmcli("wlan0:--\neth0:\n").is_empty());
    }
}
