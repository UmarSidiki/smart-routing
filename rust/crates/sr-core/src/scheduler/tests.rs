use std::sync::Arc;

use super::*;
use crate::clock::ManualClock;

fn nic(name: &str, index: u32, phone: bool) -> NicSpec {
    NicSpec {
        name: name.into(),
        index,
        ip4: Some(format!("10.0.{index}.2").parse().unwrap()),
        ip6: None,
        weight: 1.0,
        phone,
        usable: true,
    }
}

fn setup(settings: Settings, nics: &[NicSpec]) -> (Scheduler, ManualClock) {
    let clock = ManualClock::default();
    let mut s = Scheduler::new(Arc::new(clock.clone()), 7, settings);
    s.update(nics);
    for (id, f) in s.probes_due() {
        s.report_probe(id, f, true);
    }
    (s, clock)
}

fn static_settings() -> Settings {
    Settings {
        auto: false,
        ..Settings::default()
    }
}

fn no_counters() -> impl FnMut(&str, u32) -> Option<(u64, u64)> {
    |_, _| Some((0, 0))
}

#[test]
fn spreads_flows_evenly_by_static_weight() {
    let mut a = nic("a", 1, false);
    a.weight = 2.0;
    let (mut s, _) = setup(static_settings(), &[a, nic("b", 2, false)]);
    let (mut on_a, mut on_b) = (0, 0);
    for _ in 0..30 {
        let l = s.acquire(Family::V4, &[], None).unwrap();
        if l.slot == s.slot_id("a").unwrap() {
            on_a += 1
        } else {
            on_b += 1
        }
    }
    assert_eq!((on_a, on_b), (20, 10));
}

#[test]
fn skips_links_that_are_down_when_others_are_up() {
    let (mut s, _) = setup(static_settings(), &[nic("a", 1, false), nic("b", 2, false)]);
    let b = s.slot_id("b").unwrap();
    s.report_probe(b, Family::V4, false);
    for _ in 0..5 {
        assert_eq!(
            s.acquire(Family::V4, &[], None).unwrap().slot,
            s.slot_id("a").unwrap()
        );
    }
}

#[test]
fn uses_a_down_link_as_last_resort() {
    let (mut s, _) = setup(static_settings(), &[nic("a", 1, false)]);
    let a = s.slot_id("a").unwrap();
    s.report_probe(a, Family::V4, false);
    assert!(s.acquire(Family::V4, &[], None).is_some());
}

#[test]
fn retry_skip_list_is_honoured() {
    let (mut s, _) = setup(static_settings(), &[nic("a", 1, false), nic("b", 2, false)]);
    let a = s.slot_id("a").unwrap();
    assert_eq!(
        s.acquire(Family::V4, &[a], None).unwrap().slot,
        s.slot_id("b").unwrap()
    );
    assert!(s
        .acquire(Family::V4, &[a, s.slot_id("b").unwrap()], None)
        .is_none());
}

#[test]
fn failure_cooldown_expires() {
    let (mut s, clock) = setup(static_settings(), &[nic("a", 1, false), nic("b", 2, false)]);
    let a = s.slot_id("a").unwrap();
    s.report_failure(a, Family::V4, 10.0);
    for _ in 0..4 {
        assert_ne!(s.acquire(Family::V4, &[], None).unwrap().slot, a);
    }
    clock.advance(11.0);
    let hit = (0..8).any(|_| s.acquire(Family::V4, &[], None).unwrap().slot == a);
    assert!(hit);
}

#[test]
fn release_frees_the_slot_of_a_vanished_link() {
    let (mut s, _) = setup(static_settings(), &[nic("a", 1, false)]);
    let l = s.acquire(Family::V4, &[], None).unwrap();
    s.update(&[]);
    assert_eq!(s.snapshot().len(), 1, "kept while a flow uses it");
    s.release(l);
    assert!(s.snapshot().is_empty());
}

#[test]
fn address_change_resets_state() {
    let (mut s, _) = setup(static_settings(), &[nic("a", 1, false)]);
    let mut moved = nic("a", 1, false);
    moved.ip4 = Some("192.168.1.9".parse().unwrap());
    s.update(&[moved]);
    assert_eq!(s.snapshot()[0].state[0], LinkState::Unknown);
}

#[test]
fn failed_probe_while_carrying_asks_for_recheck_not_down() {
    let (mut s, _) = setup(
        Settings::default(),
        &[nic("a", 1, false), nic("b", 2, false)],
    );
    let a = s.slot_id("a").unwrap();
    let l = s.acquire(Family::V4, &[], None).unwrap();
    let busy = l.slot;
    s.record(l, Direction::Down, 1_000_000);
    s.tick(1.0, &mut no_counters());
    s.report_probe(busy, Family::V4, false);
    let snap = s.snapshot();
    let st = snap
        .iter()
        .find(|x| x.name == if busy == a { "a" } else { "b" })
        .unwrap();
    assert_eq!(st.state[0], LinkState::Up);
    assert_eq!(
        s.probes_due().iter().filter(|(id, _)| *id == busy).count(),
        1,
        "rechecked at once"
    );
}

#[test]
fn probes_follow_cadence() {
    let (mut s, clock) = setup(static_settings(), &[nic("a", 1, false)]);
    assert!(s.probes_due().is_empty());
    clock.advance(PROBE_EVERY_UP + 0.1);
    assert_eq!(s.probes_due().len(), 1);
    assert!(s.probes_due().is_empty(), "not handed out twice");
}

#[test]
fn down_links_are_probed_faster() {
    let (mut s, clock) = setup(static_settings(), &[nic("a", 1, false)]);
    let a = s.slot_id("a").unwrap();
    s.report_probe(a, Family::V4, false);
    clock.advance(PROBE_EVERY_DOWN + 0.1);
    assert_eq!(s.probes_due().len(), 1);
}

#[test]
fn auto_weights_follow_measured_speed() {
    let (mut s, _) = setup(
        Settings::default(),
        &[nic("fast", 1, false), nic("slow", 2, false)],
    );
    let (fast, slow) = (s.slot_id("fast").unwrap(), s.slot_id("slow").unwrap());
    let lf = lease_on(&mut s, fast);
    let ls = lease_on(&mut s, slow);
    for _ in 0..10 {
        s.record(lf, Direction::Down, 4_000_000);
        s.record(ls, Direction::Down, 1_000_000);
        s.tick(1.0, &mut no_counters());
    }
    let snap = s.snapshot();
    let w = |n: &str| snap.iter().find(|x| x.name == n).unwrap().weight[0];
    assert!((w("fast") - 1.0).abs() < 1e-9);
    assert!(
        w("slow") < 0.5 + 1e-9 && w("slow") >= MIN_WEIGHT - 1e-9,
        "slow={}",
        w("slow")
    );
}

fn lease_on(s: &mut Scheduler, want: SlotId) -> Lease {
    let others: Vec<SlotId> = s.slot_ids().into_iter().filter(|id| *id != want).collect();
    s.acquire(Family::V4, &others, None).unwrap()
}

#[test]
fn idle_flows_do_not_count_as_busy() {
    let (mut s, _) = setup(
        Settings::default(),
        &[nic("a", 1, false), nic("b", 2, false)],
    );
    let a = s.slot_id("a").unwrap();
    for _ in 0..4 {
        lease_on(&mut s, a);
    }
    for _ in 0..3 {
        s.tick(1.0, &mut no_counters());
    }
    // a holds 4 idle connections; it must not be penalised for them.
    let hit_a = (0..10)
        .filter(|_| {
            let l = s.acquire(Family::V4, &[], None).unwrap();
            let on_a = l.slot == a;
            s.release(l);
            on_a
        })
        .count();
    assert!(hit_a > 0 && hit_a < 10, "hit_a={hit_a}");
}

#[test]
fn ipv6_auto_balances_only_when_every_link_has_it() {
    let mut a = nic("a", 1, false);
    a.ip6 = Some("2001:db8::1".parse().unwrap());
    let b = nic("b", 2, false);
    let (mut s, _) = setup(Settings::default(), &[a.clone(), b]);
    let a_id = s.slot_id("a").unwrap();
    s.report_probe(a_id, Family::V6, true);
    assert!(!s.v6_allowed());
    let mut b6 = nic("b", 2, false);
    b6.ip6 = Some("2001:db8::2".parse().unwrap());
    s.update(&[a, b6]);
    for n in ["a", "b"] {
        let id = s.slot_id(n).unwrap();
        s.report_probe(id, Family::V6, true);
    }
    assert!(s.v6_allowed());
    s.settings.v6 = V6Mode::Off;
    assert!(!s.v6_allowed());
}

#[test]
fn phone_stays_on_standby_while_others_have_room() {
    let (mut s, _) = setup(
        Settings::default(),
        &[nic("wifi", 1, false), nic("phone", 2, true)],
    );
    let (wifi, phone) = (s.slot_id("wifi").unwrap(), s.slot_id("phone").unwrap());
    let (lw, lp) = (lease_on(&mut s, wifi), lease_on(&mut s, phone));
    for _ in 0..5 {
        s.record(lw, Direction::Down, 2_000_000);
        s.record(lp, Direction::Down, 100_000);
        s.tick(1.0, &mut no_counters());
    }
    s.release(lw);
    s.release(lp);
    s.tick(5.0, &mut no_counters());
    for _ in 0..10 {
        let l = s.acquire(Family::V4, &[], None).unwrap();
        assert_eq!(l.slot, wifi);
        s.release(l);
    }
}

#[test]
fn phone_cools_after_sustained_heavy_use() {
    let settings = Settings {
        phone_cooling: true,
        cool_mbit: 8.0,
        ..Settings::default()
    };
    let (mut s, _) = setup(settings, &[nic("wifi", 1, false), nic("phone", 2, true)]);
    let phone = s.slot_id("phone").unwrap();
    let lp = lease_on(&mut s, phone);
    for _ in 0..200 {
        s.record(lp, Direction::Down, 2_000_000);
        s.tick(1.0, &mut no_counters());
    }
    assert!(
        s.snapshot()
            .iter()
            .find(|x| x.name == "phone")
            .unwrap()
            .cooling
    );
    assert_eq!(s.effective_limit("phone", 0.0), 8.0);
    assert_eq!(s.effective_limit("phone", 4.0), 4.0);
    for _ in 0..200 {
        s.tick(1.0, &mut no_counters());
    }
    assert!(
        !s.snapshot()
            .iter()
            .find(|x| x.name == "phone")
            .unwrap()
            .cooling
    );
}

#[test]
fn game_mode_keeps_an_app_on_its_link() {
    let settings = Settings {
        game_mode: true,
        auto: false,
        ..Settings::default()
    };
    let (mut s, _) = setup(settings, &[nic("a", 1, false), nic("b", 2, false)]);
    let first = s.acquire(Family::V4, &[], Some(5000)).unwrap();
    s.track_udp(first.slot, 5000);
    for _ in 0..10 {
        assert_eq!(
            s.acquire(Family::V4, &[], Some(5000)).unwrap().slot,
            first.slot
        );
    }
    // Other traffic stays off the link a game is using.
    for _ in 0..10 {
        assert_ne!(s.acquire(Family::V4, &[], None).unwrap().slot, first.slot);
    }
    s.untrack_udp(5000);
    let hit = (0..10).any(|_| s.acquire(Family::V4, &[], None).unwrap().slot == first.slot);
    assert!(hit);
}

#[test]
fn capped_link_peak_is_clamped() {
    let (mut s, _) = setup(
        Settings::default(),
        &[nic("a", 1, false), nic("b", 2, false)],
    );
    s.limits.set("a", 8.0);
    let a = s.slot_id("a").unwrap();
    let la = lease_on(&mut s, a);
    for _ in 0..5 {
        s.record(la, Direction::Down, 5_000_000);
        s.tick(1.0, &mut no_counters());
    }
    let peak = s.snapshot().iter().find(|x| x.name == "a").unwrap().peak[0];
    assert!(peak <= 8.0 * BYTES_PER_MBIT + 1.0, "peak={peak}");
}

#[test]
fn an_app_rule_limits_its_connections_and_uses_the_backup_when_they_are_down() {
    let (mut s, _) = setup(
        static_settings(),
        &[nic("wifi", 1, false), nic("phone", 2, true)],
    );
    let wifi = s.slot_id("wifi").unwrap();
    let phone = s.slot_id("phone").unwrap();
    let only_wifi: HashSet<String> = ["wifi".to_owned()].into();
    for _ in 0..6 {
        assert_eq!(
            s.acquire_app(Family::V4, &[], None, Some(&only_wifi), Some("phone"))
                .unwrap()
                .slot,
            wifi
        );
    }
    let missing: HashSet<String> = ["gone".to_owned()].into();
    assert_eq!(
        s.acquire_app(Family::V4, &[], None, Some(&missing), Some("phone"))
            .unwrap()
            .slot,
        phone,
        "backup used when the chosen connections are not there"
    );
    assert!(
        s.acquire_app(Family::V4, &[], None, Some(&missing), None)
            .is_none(),
        "a rule with no usable connection refuses the flow"
    );
}

#[test]
fn an_app_rule_falls_back_only_when_every_chosen_connection_is_down() {
    let (mut s, _) = setup(
        static_settings(),
        &[nic("wifi", 1, false), nic("phone", 2, true)],
    );
    let wifi = s.slot_id("wifi").unwrap();
    s.report_probe(wifi, Family::V4, false);
    let only_wifi: HashSet<String> = ["wifi".to_owned()].into();
    let lease = s
        .acquire_app(Family::V4, &[], None, Some(&only_wifi), Some("phone"))
        .unwrap();
    assert_eq!(lease.slot, s.slot_id("phone").unwrap());
}

#[test]
fn a_connection_that_is_off_gets_no_flows_and_no_probes() {
    let mut off = nic("off", 2, true);
    off.usable = false;
    let (mut s, clock) = setup(static_settings(), &[nic("on", 1, false), off.clone()]);
    let on_id = s.slot_id("on").unwrap();
    for _ in 0..10 {
        let lease = s.acquire(Family::V4, &[], None).unwrap();
        assert_eq!(lease.slot, on_id);
    }
    clock.advance(PROBE_EVERY_PHONE + 1.0);
    assert!(s.probes_due().iter().all(|(id, _)| *id == on_id));
    let stats = s.snapshot();
    let row = stats.iter().find(|x| x.name == "off").unwrap();
    assert!(row.present && !row.usable);
}

#[test]
fn a_connection_that_is_off_never_carries_a_flow_even_alone() {
    let mut off = nic("off", 1, false);
    off.usable = false;
    let (mut s, _) = setup(static_settings(), &[off]);
    assert!(s.acquire(Family::V4, &[], None).is_none());
}

#[test]
fn a_connection_that_is_off_does_not_block_ipv6() {
    let mut a = nic("a", 1, false);
    a.ip6 = Some("2001:db8::1".parse().unwrap());
    let mut off = nic("b", 2, false);
    off.usable = false;
    let (mut s, _) = setup(Settings::default(), &[a, off]);
    let a_id = s.slot_id("a").unwrap();
    s.report_probe(a_id, Family::V6, true);
    assert!(s.v6_allowed());
}
