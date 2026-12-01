use super::*;

fn nic(name: &str, gw: bool) -> Interface {
    Interface {
        name: name.into(),
        state: "UP".into(),
        ipv4: vec!["192.168.1.20".into()],
        ipv6: vec![],
        gateway: gw.then(|| "192.168.1.1".into()),
        candidate: true,
        tun: false,
        ..Interface::default()
    }
}

fn healthy() -> Facts {
    Facts {
        interfaces: vec![nic("wlan0", true), nic("eth0", true)],
        is_root: true,
        legacy_scripts: false,
        legacy_service: false,
        ip_found: true,
        has_systemd: true,
        service_installed: true,
        service_active: Some(true),
        config_found: true,
        version: "1".into(),
        os: "linux".into(),
        hash_v4: Some("1".into()),
        hash_v6: Some("1".into()),
        service_version: Some("1".into()),
        secrets: Vec::new(),
        vpn_mode: false,
    }
}

#[test]
fn a_healthy_setup_passes_everything() {
    assert_eq!(overall(&run_checks(&healthy())), Level::Ok);
}

#[test]
fn no_connection_is_a_failure_and_one_is_a_warning() {
    let mut f = healthy();
    f.interfaces.clear();
    assert_eq!(overall(&run_checks(&f)), Level::Fail);
    f.interfaces = vec![nic("wlan0", true)];
    assert_eq!(run_checks(&f)[0].level, Level::Warn);
}

#[test]
fn a_stopped_service_says_how_to_fix_it() {
    let mut f = healthy();
    f.service_active = Some(false);
    let c = run_checks(&f);
    let svc = c.iter().find(|c| c.name == "Background service").unwrap();
    assert_eq!(svc.level, Level::Fail);
    assert!(svc.fix.contains("systemctl"));
}

#[test]
fn the_report_contains_no_addresses() {
    let f = healthy();
    let r = report(
        &f,
        &run_checks(&f),
        "link up 192.168.1.20 via fe80::1ff:fe23:4567:890a aa:bb:cc:dd:ee:ff",
    );
    for leak in ["192.168", "fe80", "aa:bb"] {
        assert!(!r.contains(leak), "{leak} leaked:\n{r}");
    }
    assert!(r.contains("wlan0") && r.contains("[ipv6]") && r.contains("x.x.x.x"));
}

#[test]
fn reports_hide_network_names_serials_and_the_home_path() {
    let mut f = healthy();
    f.secrets = vec![
        "Home-5G".into(),
        "ABC123".into(),
        "/home/umar".into(),
        "umar".into(),
    ];
    let r = report(
        &f,
        &run_checks(&f),
        "joined Home-5G from /home/umar (user umar), phone serial ABC123",
    );
    for leak in ["Home-5G", "ABC123", "/home/umar", "umar"] {
        assert!(!r.contains(leak), "{leak} leaked:\n{r}");
    }
    assert!(r.contains("[hidden]"));
}

#[test]
fn a_different_service_version_is_a_warning() {
    let mut f = healthy();
    f.service_version = Some("0.0.9".into());
    let c = run_checks(&f);
    let ver = c.iter().find(|c| c.name == "Service version").unwrap();
    assert_eq!(ver.level, Level::Warn);
    assert!(ver.detail.contains("0.0.9"));
    assert_eq!(ver.action, Some(Fix::InstallService));
}

#[test]
fn an_old_service_is_flagged_with_an_install_fix() {
    let mut f = healthy();
    f.legacy_service = true;
    let c = run_checks(&f);
    let old = c.iter().find(|c| c.name == "Old service").unwrap();
    assert_eq!(old.level, Level::Fail);
    assert_eq!(old.action, Some(Fix::InstallService));
}

#[test]
fn a_missing_vpn_adapter_offers_a_restart() {
    let mut f = healthy();
    f.vpn_mode = true;
    let c = run_checks(&f);
    let vpn = c.iter().find(|c| c.name == "VPN adapter").unwrap();
    assert_eq!(vpn.level, Level::Fail);
    assert_eq!(vpn.action, Some(Fix::RestartService));
}

#[test]
fn every_problem_has_an_automatic_action_or_manual_instruction() {
    let mut f = healthy();
    f.legacy_scripts = true;
    f.legacy_service = true;
    f.ip_found = false;
    f.is_root = false;
    f.service_active = Some(false);
    f.config_found = false;
    f.vpn_mode = true;
    f.version = "0.3.0".into();
    f.service_version = Some("0.2.0".into());
    f.hash_v4 = Some("0".into());
    let c = run_checks(&f);
    for check in &c {
        if check.level != Level::Ok {
            assert!(
                check.action.is_some() || !check.fix.is_empty(),
                "{} has no way forward",
                check.name
            );
        }
    }
}

#[test]
fn ipv4_mapped_ipv6_is_masked() {
    assert_eq!(
        redact::scrub("peer ::ffff:203.0.113.9 connected"),
        "peer x.x.x.x connected"
    );
}

#[test]
fn scrub_leaves_times_and_plain_words_alone() {
    assert_eq!(
        redact::scrub("12:30:45 started v1.2 ok."),
        "12:30:45 started v1.2 ok."
    );
}

#[test]
fn multipath_hashing_off_is_a_warning() {
    let mut f = healthy();
    f.hash_v4 = Some("0".into());
    let c = run_checks(&f);
    let hash = c.iter().find(|c| c.name == "Multipath hashing").unwrap();
    assert_eq!(hash.level, Level::Warn);
    assert!(hash.detail.starts_with("Off"));
    assert_eq!(hash.action, Some(Fix::RestartService));
}

#[test]
fn old_route_scripts_are_flagged_with_a_fix() {
    let mut f = healthy();
    f.legacy_scripts = true;
    let c = run_checks(&f);
    let old = c.iter().find(|c| c.name == "Old version").unwrap();
    assert_eq!(old.level, Level::Fail);
    assert_eq!(old.action, Some(Fix::DisableLegacy));
}
