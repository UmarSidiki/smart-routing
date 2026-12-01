//! Windows: PowerShell prints JSON, so parsing is `serde_json` rather than text scraping.

use serde::Deserialize;
use sr_linux::model::Interface;

/// Run to list links: one object per adapter.
pub const LINKS_SCRIPT: &str = "Get-NetIPConfiguration -All | ForEach-Object { [pscustomobject]@{ Name=$_.InterfaceAlias; Index=$_.InterfaceIndex; Up=($_.NetAdapter.Status -eq 'Up'); IPv4=@($_.IPv4Address.IPAddress); IPv6=@($_.IPv6Address.IPAddress); Gateway=$_.IPv4DefaultGateway.NextHop } } | ConvertTo-Json -Compress";
pub const COUNTERS_SCRIPT: &str = "Get-NetAdapterStatistics | Select-Object Name,ReceivedBytes,SentBytes | ConvertTo-Json -Compress";

/// PowerShell emits a bare object for one item and an array for several; one value may also be
/// a string where a list is expected.
#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany<T> {
    Many(Vec<T>),
    One(T),
}

impl<T> OneOrMany<T> {
    fn into_vec(self) -> Vec<T> {
        match self {
            Self::Many(v) => v,
            Self::One(x) => vec![x],
        }
    }
}

fn list<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(Option::<OneOrMany<String>>::deserialize(d)?
        .map(OneOrMany::into_vec)
        .unwrap_or_default())
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawLink {
    name: String,
    index: u32,
    up: bool,
    #[serde(default, deserialize_with = "list")]
    i_pv4: Vec<String>,
    #[serde(default, deserialize_with = "list")]
    i_pv6: Vec<String>,
    gateway: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawCounters {
    name: String,
    received_bytes: u64,
    sent_bytes: u64,
}

/// Interfaces plus their OS index (needed to match Windows adapters).
pub fn parse_links(json: &str) -> Result<Vec<(Interface, u32)>, String> {
    let raw: OneOrMany<RawLink> =
        serde_json::from_str(json.trim()).map_err(|e| format!("bad adapter list: {e}"))?;
    Ok(raw
        .into_vec()
        .into_iter()
        .map(|r| {
            let virt = ["vEthernet", "Loopback", "isatap", "Teredo"]
                .iter()
                .any(|v| r.name.contains(v));
            let iface = Interface {
                candidate: !virt,
                tun: r.name.to_lowercase().contains("wintun"),
                state: if r.up { "UP" } else { "DOWN" }.to_owned(),
                ipv4: r.i_pv4,
                ipv6: r
                    .i_pv6
                    .into_iter()
                    .filter(|a| !a.starts_with("fe80"))
                    .collect(),
                gateway: r.gateway.filter(|g| !g.is_empty() && g != "0.0.0.0"),
                name: r.name,
                ..Interface::default()
            };
            (iface, r.index)
        })
        .collect())
}

pub fn parse_counters(json: &str) -> Result<Vec<(String, u64, u64)>, String> {
    let raw: OneOrMany<RawCounters> =
        serde_json::from_str(json.trim()).map_err(|e| format!("bad counters: {e}"))?;
    Ok(raw
        .into_vec()
        .into_iter()
        .map(|c| (c.name, c.received_bytes, c.sent_bytes))
        .collect())
}

#[cfg(target_os = "windows")]
pub struct Windows;

#[cfg(target_os = "windows")]
fn powershell(script: &str) -> Result<String, String> {
    crate::run(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    )
}

#[cfg(target_os = "windows")]
impl crate::Platform for Windows {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn interfaces(&self) -> Result<Vec<Interface>, String> {
        Ok(parse_links(&powershell(LINKS_SCRIPT)?)?
            .into_iter()
            .map(|(i, _)| i)
            .collect())
    }

    fn counters(&self, link: &str) -> Option<(u64, u64)> {
        let all = parse_counters(&powershell(COUNTERS_SCRIPT).ok()?).ok()?;
        all.into_iter().find(|c| c.0 == link).map(|c| (c.1, c.2))
    }

    fn interface_index(&self, link: &str) -> Option<u32> {
        parse_links(&powershell(LINKS_SCRIPT).ok()?)
            .ok()?
            .into_iter()
            .find(|(i, _)| i.name == link)
            .map(|(_, n)| n)
    }

    fn can_route(&self) -> bool {
        false
    }

    fn apply(&self, _: &sr_linux::model::RoutePlan) -> Result<(), String> {
        Err(crate::NO_ROUTES.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_several_adapters() {
        let j = r#"[{"Name":"Ethernet","Index":12,"Up":true,"IPv4":"192.168.0.5","IPv6":["fe80::1","2001:db8::9"],"Gateway":"192.168.0.1"},
{"Name":"Wi-Fi","Index":7,"Up":false,"IPv4":["10.0.0.4"],"IPv6":null,"Gateway":null},
{"Name":"vEthernet (WSL)","Index":30,"Up":true,"IPv4":["172.30.0.1"],"IPv6":[],"Gateway":""}]"#;
        let v = parse_links(j).unwrap();
        assert_eq!(v.len(), 3);
        let (eth, idx) = &v[0];
        assert_eq!(
            (eth.name.as_str(), *idx, eth.is_up()),
            ("Ethernet", 12, true)
        );
        assert_eq!(
            (eth.ipv4.clone(), eth.ipv6.clone()),
            (
                vec!["192.168.0.5".to_owned()],
                vec!["2001:db8::9".to_owned()]
            )
        );
        assert_eq!(eth.gateway.as_deref(), Some("192.168.0.1"));
        assert!(!v[1].0.is_up() && v[1].0.gateway.is_none() && v[1].0.ipv6.is_empty());
        assert!(!v[2].0.candidate && v[2].0.gateway.is_none());
    }

    #[test]
    fn a_single_adapter_comes_as_a_bare_object() {
        let j = r#"{"Name":"Ethernet","Index":3,"Up":true,"IPv4":"1.2.3.4","IPv6":null,"Gateway":"1.2.3.1"}"#;
        assert_eq!(parse_links(j).unwrap().len(), 1);
    }

    #[test]
    fn counters_parse_for_one_or_many() {
        let one = r#"{"Name":"Ethernet","ReceivedBytes":10,"SentBytes":4}"#;
        assert_eq!(
            parse_counters(one).unwrap(),
            vec![("Ethernet".to_owned(), 10, 4)]
        );
        assert_eq!(parse_counters(&format!("[{one},{one}]")).unwrap().len(), 2);
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(parse_links("not json").is_err());
        assert!(parse_counters("").is_err());
    }
}
