//! macOS: parse `ifconfig -a`, `netstat -rn -f inet` and `netstat -in`.

use std::collections::HashMap;

use sr_linux::model::Interface;

/// Interfaces with state from `status:`/flags, addresses and the default gateway from `routes`.
pub fn parse_interfaces(ifconfig: &str, netstat_routes: &str) -> Vec<Interface> {
    let gateways = default_gateways(netstat_routes);
    let mut out: Vec<Interface> = Vec::new();
    for line in ifconfig.lines() {
        if !line.starts_with(['\t', ' ']) {
            let Some((name, rest)) = line.split_once(": ") else {
                continue;
            };
            let up = rest
                .split(['<', '>'])
                .nth(1)
                .is_some_and(|f| f.split(',').any(|x| x == "UP"));
            out.push(Interface {
                name: name.to_owned(),
                state: if up { "UP" } else { "DOWN" }.to_owned(),
                gateway: gateways.get(name).cloned(),
                candidate: is_candidate(name),
                tun: name.starts_with("utun"),
                ..Interface::default()
            });
            continue;
        }
        let Some(cur) = out.last_mut() else { continue };
        let mut words = line.split_whitespace();
        match (words.next(), words.next()) {
            (Some("inet"), Some(a)) => cur.ipv4.push(a.to_owned()),
            (Some("inet6"), Some(a)) if !a.starts_with("fe80") => {
                cur.ipv6.push(a.split('%').next().unwrap_or(a).to_owned())
            }
            (Some("status:"), Some("inactive")) => cur.state = "DOWN".into(),
            _ => {}
        }
    }
    out
}

/// Real network ports only: skip loopback, tunnels, bridges and Apple's internal links.
pub fn is_candidate(name: &str) -> bool {
    name.starts_with("en") && name[2..].chars().all(|c| c.is_ascii_digit()) && name.len() > 2
}

/// Interface name -> gateway for `default` rows. Rows flagged `I` are interface-scoped copies, kept
/// only when that interface has no other default.
pub fn default_gateways(netstat_routes: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in netstat_routes.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() >= 4 && f[0] == "default" && f[1].parse::<std::net::IpAddr>().is_ok() {
            map.entry(f[3].to_owned())
                .or_insert_with(|| f[1].to_owned());
        }
    }
    map
}

/// `netstat -in` rows like `en0 1500 <Link#6> aa:bb:… 123 0 456 0 0`: name -> (index, rx, tx bytes)
/// is not in that form; indexes only. Use `netstat -ibn` for bytes via [`parse_bytes`].
pub fn parse_indexes(netstat_in: &str) -> HashMap<String, u32> {
    netstat_in
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let n = f.get(2)?.strip_prefix("<Link#")?.strip_suffix('>')?;
            Some((f[0].trim_end_matches('*').to_owned(), n.parse().ok()?))
        })
        .collect()
}

/// `netstat -ibn` link rows: name -> (rx bytes, tx bytes).
pub fn parse_bytes(netstat_ib: &str) -> HashMap<String, (u64, u64)> {
    netstat_ib
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            f.iter().any(|w| w.starts_with("<Link#")).then_some(())?;
            // With a MAC column: Name Mtu Network Address Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll
            let tail = &f[f.len().checked_sub(7)?..];
            Some((
                f[0].trim_end_matches('*').to_owned(),
                (tail[2].parse().ok()?, tail[5].parse().ok()?),
            ))
        })
        .collect()
}

#[cfg(target_os = "macos")]
pub struct Mac;

#[cfg(target_os = "macos")]
impl crate::Platform for Mac {
    fn name(&self) -> &'static str {
        "macos"
    }

    fn interfaces(&self) -> Result<Vec<Interface>, String> {
        Ok(parse_interfaces(
            &crate::run("ifconfig", &["-a"])?,
            &crate::run("netstat", &["-rn", "-f", "inet"])?,
        ))
    }

    fn counters(&self, link: &str) -> Option<(u64, u64)> {
        parse_bytes(&crate::run("netstat", &["-ibn"]).ok()?)
            .get(link)
            .copied()
    }

    fn interface_index(&self, link: &str) -> Option<u32> {
        parse_indexes(&crate::run("netstat", &["-in"]).ok()?)
            .get(link)
            .copied()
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

    const IFCONFIG: &str = "lo0: flags=8049<UP,LOOPBACK,RUNNING,MULTICAST> mtu 16384\n\tinet 127.0.0.1 netmask 0xff000000\n\
en0: flags=8863<UP,BROADCAST,SMART,RUNNING,SIMPLEX,MULTICAST> mtu 1500\n\tether aa:bb:cc:dd:ee:ff\n\tinet6 fe80::1%en0 prefixlen 64\n\tinet 192.168.1.20 netmask 0xffffff00 broadcast 192.168.1.255\n\tinet6 2001:db8::5 prefixlen 64\n\tstatus: active\n\
en5: flags=8863<UP,BROADCAST,SMART,RUNNING,SIMPLEX,MULTICAST> mtu 1500\n\tinet 172.20.10.2 netmask 0xfffffff0\n\tstatus: inactive\n\
utun3: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1380\n\tinet 10.8.0.2 --> 10.8.0.2 netmask 0xffffffff\n";
    const ROUTES: &str = "Routing tables\n\nInternet:\nDestination        Gateway            Flags           Netif Expire\ndefault            192.168.1.1        UGScg             en0\ndefault            172.20.10.1        UGScIg            en5\n127                127.0.0.1          UCS               lo0\n";

    #[test]
    fn parses_links_addresses_state_and_gateway() {
        let v = parse_interfaces(IFCONFIG, ROUTES);
        let en0 = v.iter().find(|i| i.name == "en0").unwrap();
        assert_eq!(
            (en0.ipv4.clone(), en0.ipv6.clone()),
            (
                vec!["192.168.1.20".to_owned()],
                vec!["2001:db8::5".to_owned()]
            )
        );
        assert_eq!(en0.gateway.as_deref(), Some("192.168.1.1"));
        assert!(en0.is_up() && en0.candidate);
        assert!(!v.iter().find(|i| i.name == "en5").unwrap().is_up());
        assert!(v.iter().find(|i| i.name == "utun3").unwrap().tun);
        assert!(!v.iter().find(|i| i.name == "lo0").unwrap().candidate);
    }

    #[test]
    fn candidates_are_only_ethernet_style_ports() {
        assert!(is_candidate("en0") && is_candidate("en12"));
        assert!(!["en", "bridge0", "awdl0", "lo0", "utun1", "ap1"]
            .iter()
            .any(|n| is_candidate(n)));
    }

    #[test]
    fn indexes_and_bytes_from_netstat() {
        let t = "Name  Mtu   Network       Address            Ipkts Ierrs     Ibytes    Opkts Oerrs     Obytes  Coll\nen0   1500  <Link#6>    aa:bb:cc:dd:ee:ff   1000     0    5000000     900     0    2500000     0\nen0   1500  192.168.1     192.168.1.20       1000     -    5000000     900     -    2500000     -\n";
        assert_eq!(parse_indexes(t).get("en0"), Some(&6));
        assert_eq!(parse_bytes(t).get("en0"), Some(&(5_000_000, 2_500_000)));
    }
}
