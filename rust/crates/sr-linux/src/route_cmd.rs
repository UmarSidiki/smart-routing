use crate::model::{RoutePlan, Uplink, V6Policy};

const BLOCKS: [&str; 2] = ["::/1", "8000::/1"];

/// A default route over `links`, or `None` when there is no link to put in it.
fn default_route(
    family: &str,
    metric: u32,
    links: &[(&str, Option<&str>, u32)],
) -> Option<Vec<String>> {
    let mut base = vec![
        family.to_owned(),
        "route".into(),
        "replace".into(),
        "default".into(),
        "metric".into(),
        metric.to_string(),
    ];
    match links {
        [] => None,
        [(name, gateway, _)] => {
            if let Some(g) = gateway {
                base.extend(["via".into(), (*g).to_owned()]);
            }
            base.extend(["dev".into(), (*name).to_owned()]);
            Some(base)
        }
        many => {
            for (name, gateway, weight) in many {
                base.push("nexthop".into());
                if let Some(g) = gateway {
                    base.extend(["via".into(), (*g).to_owned()]);
                }
                base.extend([
                    "dev".into(),
                    (*name).to_owned(),
                    "weight".into(),
                    (*weight).max(1).to_string(),
                ]);
            }
            Some(base)
        }
    }
}

fn delete_route(family: &str, kind: &str, metric: u32) -> Vec<String> {
    vec![
        family.into(),
        "route".into(),
        "del".into(),
        kind.into(),
        "metric".into(),
        metric.to_string(),
    ]
}

fn block_commands(metric: u32) -> Vec<Vec<String>> {
    BLOCKS
        .iter()
        .map(|net| {
            vec![
                "-6".into(),
                "route".into(),
                "replace".into(),
                "unreachable".into(),
                (*net).to_owned(),
                "metric".into(),
                metric.to_string(),
            ]
        })
        .collect()
}

fn unblock_commands(metric: u32) -> Vec<Vec<String>> {
    BLOCKS
        .iter()
        .map(|net| {
            vec![
                "-6".into(),
                "route".into(),
                "del".into(),
                "unreachable".into(),
                (*net).to_owned(),
                "metric".into(),
                metric.to_string(),
            ]
        })
        .collect()
}

fn v6_commands(plan: &RoutePlan) -> Vec<Vec<String>> {
    match plan.v6 {
        V6Policy::Leave | V6Policy::Unmanaged => Vec::new(),
        V6Policy::Block => block_commands(plan.metric),
        V6Policy::Balance => {
            let links: Vec<(&str, Option<&str>, u32)> = plan
                .uplinks
                .iter()
                .filter(|u| u.gateway6.is_some())
                .map(|u| (u.name.as_str(), u.gateway6.as_deref(), u.weight))
                .collect();
            match default_route("-6", plan.metric, &links) {
                Some(c) => vec![c],
                None => vec![vec![
                    "-6".into(),
                    "route".into(),
                    "del".into(),
                    "default".into(),
                    "metric".into(),
                    plan.metric.to_string(),
                ]],
            }
        }
    }
}

/// The `ip` argument lists that make the routing table match the plan. `ip route replace` swaps
/// the route in one step, so a failed replace leaves the previous working route in place.
pub fn commands(plan: &RoutePlan) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    match plan.uplinks.as_slice() {
        [] => out.push(vec![
            "-4".into(),
            "route".into(),
            "del".into(),
            "default".into(),
            "metric".into(),
            plan.metric.to_string(),
        ]),
        [one] => {
            let links = [(one.name.as_str(), one.gateway.as_deref(), one.weight.max(1))];
            out.extend(default_route("-4", plan.metric, &links));
        }
        many => {
            let links: Vec<(&str, Option<&str>, u32)> = many
                .iter()
                .map(|u: &Uplink| (u.name.as_str(), u.gateway.as_deref(), u.weight.max(1)))
                .collect();
            out.extend(default_route("-4", plan.metric, &links));
        }
    }
    if matches!(plan.v6, V6Policy::Unmanaged) {
        return out;
    }
    // Remove anything an earlier plan left behind before adding this one.
    if !matches!(plan.v6, V6Policy::Block) {
        out.extend(unblock_commands(plan.metric));
    }
    if !matches!(plan.v6, V6Policy::Balance) {
        out.push(delete_route("-6", "default", plan.metric));
    }
    out.extend(v6_commands(plan));
    out
}

/// Everything `sr cleanup` removes: our routes, the IPv6 blocks and our adapters.
pub fn cleanup_commands() -> Vec<Vec<String>> {
    let mut out = vec![
        vec![
            "-4".into(),
            "route".into(),
            "del".into(),
            "default".into(),
            "metric".into(),
            "10".into(),
        ],
        delete_route("-6", "default", 10),
    ];
    out.extend(unblock_commands(10));
    for dev in ["sr0", "srp0"] {
        out.push(vec!["link".into(), "del".into(), dev.into()]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Uplink;

    fn up(n: &str, g: &str, w: u32) -> Uplink {
        Uplink {
            name: n.into(),
            gateway: Some(g.into()),
            gateway6: Some(format!("fe80::{n}")),
            weight: w,
        }
    }

    #[test]
    fn multipath_lists_every_nexthop_with_its_weight() {
        let plan = RoutePlan {
            uplinks: vec![up("eno1", "1.1.1.1", 3), up("wlan0", "2.2.2.2", 1)],
            ..Default::default()
        };
        assert_eq!(
            commands(&plan)[0].join(" "),
            "-4 route replace default metric 10 nexthop via 1.1.1.1 dev eno1 weight 3 nexthop via 2.2.2.2 dev wlan0 weight 1"
        );
    }

    #[test]
    fn single_link_uses_plain_route_and_none_clears() {
        let plan = RoutePlan {
            uplinks: vec![up("eno1", "1.1.1.1", 1)],
            ..Default::default()
        };
        assert_eq!(
            commands(&plan)[0].join(" "),
            "-4 route replace default metric 10 via 1.1.1.1 dev eno1"
        );
        let cleared = commands(&RoutePlan::default());
        assert_eq!(cleared[0].join(" "), "-4 route del default metric 10");
        assert!(cleared
            .iter()
            .any(|c| c.join(" ") == "-6 route del default metric 10"));
    }

    #[test]
    fn every_link_with_ipv6_gets_a_v6_multipath_default() {
        let plan = RoutePlan {
            uplinks: vec![up("eno1", "1.1.1.1", 3), up("wlan0", "2.2.2.2", 1)],
            v6: V6Policy::Balance,
            ..Default::default()
        };
        let cmds = commands(&plan)
            .iter()
            .map(|c| c.join(" "))
            .collect::<Vec<_>>();
        assert!(
            cmds.contains(&"-6 route replace default metric 10 nexthop via fe80::eno1 dev eno1 weight 3 nexthop via fe80::wlan0 dev wlan0 weight 1".to_owned()),
            "{cmds:?}"
        );
        assert!(
            !cmds.iter().any(|c| c.contains("replace unreachable")),
            "no block when every link has IPv6"
        );
    }

    #[test]
    fn mixed_ipv6_blocks_with_unreachable_routes() {
        let plan = RoutePlan {
            uplinks: vec![up("eno1", "1.1.1.1", 1)],
            v6: V6Policy::Block,
            ..Default::default()
        };
        let cmds = commands(&plan)
            .iter()
            .map(|c| c.join(" "))
            .collect::<Vec<_>>();
        assert!(cmds.contains(&"-6 route replace unreachable ::/1 metric 10".to_owned()));
        assert!(cmds.contains(&"-6 route replace unreachable 8000::/1 metric 10".to_owned()));
    }

    #[test]
    fn leaving_ipv6_alone_removes_what_we_added() {
        let plan = RoutePlan {
            uplinks: vec![up("eno1", "1.1.1.1", 1)],
            v6: V6Policy::Leave,
            ..Default::default()
        };
        let cmds = commands(&plan)
            .iter()
            .map(|c| c.join(" "))
            .collect::<Vec<_>>();
        for expected in [
            "-6 route del default metric 10",
            "-6 route del unreachable ::/1 metric 10",
            "-6 route del unreachable 8000::/1 metric 10",
        ] {
            assert!(cmds.contains(&expected.to_owned()), "{expected} missing");
        }
    }

    #[test]
    fn unmanaged_ipv6_emits_no_ipv6_commands() {
        let plan = RoutePlan {
            uplinks: vec![up("eno1", "1.1.1.1", 1)],
            v6: V6Policy::Unmanaged,
            ..Default::default()
        };
        let cmds = commands(&plan);
        assert!(
            cmds.iter().all(|c| c.first().is_none_or(|a| a != "-6")),
            "{cmds:?}"
        );
    }

    #[test]
    fn cleanup_removes_routes_blocks_and_adapters() {
        let cmds = cleanup_commands()
            .iter()
            .map(|c| c.join(" "))
            .collect::<Vec<_>>();
        for expected in [
            "-4 route del default metric 10",
            "-6 route del default metric 10",
            "-6 route del unreachable ::/1 metric 10",
            "-6 route del unreachable 8000::/1 metric 10",
            "link del sr0",
            "link del srp0",
        ] {
            assert!(cmds.contains(&expected.to_owned()), "{expected} missing");
        }
    }
}
