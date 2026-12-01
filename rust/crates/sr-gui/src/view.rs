//! Pure view-model: what the window shows, derived from the engine's last round. No egui here,
//! so it is unit tested without a display.

use sr_core::family::Family;
use sr_core::scheduler::{LinkState, SlotStats};
use sr_linux::model::RoutePlan;

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub phone: bool,
    pub status: &'static str,
    pub share: u32,
    pub speed_mbit: f64,
    pub total_mb: f64,
}

pub fn status_text(state: LinkState, paused: bool, off: bool) -> &'static str {
    match (off, paused, state) {
        (true, _, _) => "off",
        (_, true, _) => "paused: no internet",
        (_, _, LinkState::Up) => "up",
        (_, _, LinkState::Down) => "no internet",
        (_, _, LinkState::Unknown) => "checking",
    }
}

pub fn rows(stats: &[SlotStats], plan: &RoutePlan) -> Vec<Row> {
    let mut rows: Vec<Row> = stats
        .iter()
        .filter(|s| s.present)
        .map(|s| {
            let paused = plan.paused.contains(&s.name);
            let share = plan
                .uplinks
                .iter()
                .find(|u| u.name == s.name)
                .map_or(0, |u| u.weight);
            Row {
                name: s.name.clone(),
                phone: s.phone,
                status: status_text(
                    s.state[Family::V4.idx()],
                    paused,
                    plan.switched_off.contains(&s.name),
                ),
                share,
                speed_mbit: (s.rate_in + s.rate_out) * 8.0 / 1_000_000.0,
                total_mb: (s.bytes_in + s.bytes_out) as f64 / 1_000_000.0,
            }
        })
        .collect();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use sr_linux::model::Uplink;

    fn stat(name: &str, state: LinkState) -> SlotStats {
        SlotStats {
            name: name.into(),
            state: [state, LinkState::Unknown],
            weight: [1.0, 1.0],
            peak: [0.0, 0.0],
            present: true,
            active: 0,
            total: 0,
            failed: 0,
            bytes_in: 1_000_000,
            bytes_out: 500_000,
            rate_in: 125_000.0,
            rate_out: 0.0,
            limit_mbit: 0.0,
            phone: false,
            cooling: false,
        }
    }

    #[test]
    fn rows_show_status_share_and_speed() {
        let plan = RoutePlan {
            uplinks: vec![Uplink {
                name: "eno1".into(),
                gateway: None,
                weight: 3,
            }],
            paused: vec!["wlan0".into()],
            ..Default::default()
        };
        let r = rows(
            &[stat("wlan0", LinkState::Down), stat("eno1", LinkState::Up)],
            &plan,
        );
        assert_eq!(
            (r[0].name.as_str(), r[0].status, r[0].share),
            ("eno1", "up", 3)
        );
        assert_eq!((r[1].status, r[1].share), ("paused: no internet", 0));
        assert!((r[0].speed_mbit - 1.0).abs() < 1e-9);
        assert!((r[0].total_mb - 1.5).abs() < 1e-9);
    }
}
