use crate::model::RoutePlan;

/// The `ip` argument lists that make the routing table match the plan. `ip route replace` swaps
/// the route in one step, so a failed replace leaves the previous working route in place.
pub fn commands(plan: &RoutePlan) -> Vec<Vec<String>> {
    let base = |extra: &[&str]| -> Vec<String> {
        ["-4", "route", "replace", "default", "metric"]
            .iter()
            .map(|s| s.to_string())
            .chain([plan.metric.to_string()])
            .chain(extra.iter().map(|s| s.to_string()))
            .collect()
    };
    match plan.uplinks.as_slice() {
        [] => vec![vec![
            "-4".into(),
            "route".into(),
            "del".into(),
            "default".into(),
            "metric".into(),
            plan.metric.to_string(),
        ]],
        [one] => {
            let mut c = base(&[]);
            if let Some(g) = &one.gateway {
                c.extend(["via".into(), g.clone()]);
            }
            c.extend(["dev".into(), one.name.clone()]);
            vec![c]
        }
        many => {
            let mut c = base(&[]);
            for u in many {
                c.push("nexthop".into());
                if let Some(g) = &u.gateway {
                    c.extend(["via".into(), g.clone()]);
                }
                c.extend([
                    "dev".into(),
                    u.name.clone(),
                    "weight".into(),
                    u.weight.max(1).to_string(),
                ]);
            }
            vec![c]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Uplink;

    fn up(n: &str, g: &str, w: u32) -> Uplink {
        Uplink {
            name: n.into(),
            gateway: Some(g.into()),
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
        assert_eq!(
            commands(&RoutePlan::default())[0].join(" "),
            "-4 route del default metric 10"
        );
    }
}
