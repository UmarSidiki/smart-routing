use std::collections::{HashMap, HashSet};

use sr_core::scheduler::V6Mode;

use crate::model::{Interface, RoutePlan, Uplink, V6Policy};

/// Decide which links share the default route.
///
/// A link is used when it is a real connection, up, has an IPv4 address and a gateway, and is not
/// switched off (weight 0). Links the health check paused are left out, but never so many that
/// no link remains.
pub fn build(
    interfaces: &[Interface],
    weights: &HashMap<String, u32>,
    paused: &HashSet<String>,
    health_on: bool,
    v6: V6Mode,
) -> RoutePlan {
    let mut plan = RoutePlan::default();
    for i in interfaces
        .iter()
        .filter(|i| i.candidate && i.is_up() && !i.ipv4.is_empty())
    {
        let Some(gw) = &i.gateway else { continue };
        let w = weights.get(&i.name).copied();
        if w == Some(0) {
            plan.switched_off.push(i.name.clone());
            continue;
        }
        plan.uplinks.push(Uplink {
            name: i.name.clone(),
            gateway: Some(gw.clone()),
            gateway6: i.gateway6.clone(),
            weight: w.unwrap_or(1).max(1),
        });
    }
    if health_on && plan.uplinks.len() >= 2 {
        let kept: Vec<Uplink> = plan
            .uplinks
            .iter()
            .filter(|u| !paused.contains(&u.name))
            .cloned()
            .collect();
        if !kept.is_empty() && kept.len() != plan.uplinks.len() {
            plan.paused = plan
                .uplinks
                .iter()
                .filter(|u| paused.contains(&u.name))
                .map(|u| u.name.clone())
                .collect();
            plan.warnings.extend(
                plan.paused
                    .iter()
                    .map(|n| format!("{n} has no internet right now and is paused")),
            );
            plan.uplinks = kept;
        }
    }
    plan.v6 = match v6 {
        V6Mode::Off => V6Policy::Block,
        V6Mode::On => V6Policy::Leave,
        V6Mode::Auto => {
            if plan.uplinks.is_empty() {
                V6Policy::Leave
            } else if plan.uplinks.iter().all(|u| u.gateway6.is_some()) {
                V6Policy::Balance
            } else {
                V6Policy::Block
            }
        }
    };
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(name: &str, gw: Option<&str>) -> Interface {
        Interface {
            name: name.into(),
            state: "UP".into(),
            ipv4: vec!["10.0.0.2".into()],
            gateway: gw.map(Into::into),
            candidate: true,
            ..Default::default()
        }
    }

    #[test]
    fn uses_links_with_gateways_and_weights() {
        let w = HashMap::from([("eno1".to_owned(), 3)]);
        let p = build(
            &[
                link("eno1", Some("1.1.1.1")),
                link("wlan0", Some("2.2.2.2")),
                link("wwan0", None),
            ],
            &w,
            &HashSet::new(),
            true,
            V6Mode::Auto,
        );
        assert_eq!(
            p.uplinks
                .iter()
                .map(|u| (u.name.as_str(), u.weight))
                .collect::<Vec<_>>(),
            [("eno1", 3), ("wlan0", 1)]
        );
    }

    #[test]
    fn weight_zero_switches_off() {
        let w = HashMap::from([("wlan0".to_owned(), 0)]);
        let p = build(
            &[
                link("eno1", Some("1.1.1.1")),
                link("wlan0", Some("2.2.2.2")),
            ],
            &w,
            &HashSet::new(),
            true,
            V6Mode::Auto,
        );
        assert_eq!(p.switched_off, ["wlan0"]);
        assert_eq!(p.uplinks.len(), 1);
    }

    #[test]
    fn paused_links_are_dropped_but_never_all() {
        let ls = [
            link("eno1", Some("1.1.1.1")),
            link("wlan0", Some("2.2.2.2")),
        ];
        let one = HashSet::from(["wlan0".to_owned()]);
        let p = build(&ls, &HashMap::new(), &one, true, V6Mode::Auto);
        assert_eq!(
            (p.uplinks.len(), p.paused.clone()),
            (1, vec!["wlan0".to_owned()])
        );
        let both = HashSet::from(["wlan0".to_owned(), "eno1".to_owned()]);
        assert_eq!(
            build(&ls, &HashMap::new(), &both, true, V6Mode::Auto)
                .uplinks
                .len(),
            2
        );
        assert_eq!(
            build(&ls, &HashMap::new(), &one, false, V6Mode::Auto)
                .uplinks
                .len(),
            2
        );
    }

    #[test]
    fn ipv6_follows_the_setting() {
        let with6 = |name: &str, gw6: Option<&str>| {
            let mut l = link(name, Some("1.1.1.1"));
            l.gateway6 = gw6.map(Into::into);
            l
        };
        let all = [
            with6("eno1", Some("fe80::1")),
            with6("wlan0", Some("fe80::2")),
        ];
        let mixed = [all[0].clone(), with6("wlan0", None)];
        let policy =
            |ls: &[Interface], mode| build(ls, &HashMap::new(), &HashSet::new(), true, mode).v6;
        assert_eq!(policy(&mixed, V6Mode::Auto), V6Policy::Block);
        assert_eq!(policy(&all, V6Mode::Auto), V6Policy::Balance);
        assert_eq!(policy(&mixed, V6Mode::On), V6Policy::Leave);
        assert_eq!(policy(&all, V6Mode::Off), V6Policy::Block);
        assert_eq!(policy(&[], V6Mode::Auto), V6Policy::Leave);
    }

    #[test]
    fn down_or_addressless_links_are_skipped() {
        let mut down = link("eno1", Some("1.1.1.1"));
        down.state = "DOWN".into();
        let mut bare = link("wlan0", Some("2.2.2.2"));
        bare.ipv4.clear();
        assert!(build(
            &[down, bare],
            &HashMap::new(),
            &HashSet::new(),
            true,
            V6Mode::Auto
        )
        .uplinks
        .is_empty());
    }
}
