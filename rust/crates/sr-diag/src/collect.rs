//! Gather `Facts` from the running system.

use std::path::Path;
use std::process::Command;

use crate::Facts;

fn service_active() -> Option<bool> {
    let out = Command::new("systemctl")
        .args(["is-active", sr_install::SERVICE])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim() == "active")
}

fn service_version() -> Option<String> {
    std::fs::read_to_string("/run/smart-routing/version")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// The service's settings when it is running, so Health knows the mode even though the system
/// file is 0600 root.
fn service_config() -> Option<sr_config::Config> {
    let client = sr_api::Client::connect_default()?;
    let reply = client.call(&sr_api::Request::GetConfig).ok()?;
    reply.config.map(|view| view.config)
}

/// Names, serials and paths that a shared report must not reveal.
fn secrets(config: &sr_config::Config) -> Vec<String> {
    let identity = sr_linux::identity::snapshot();
    let mut out: Vec<String> = identity.networks.values().cloned().collect();
    out.extend(identity.serials.values().map(|(serial, _)| serial.clone()));
    out.extend(config.links.values().filter_map(|l| l.name.clone()));
    for key in ["USER", "LOGNAME", "HOME"] {
        if let Ok(v) = std::env::var(key) {
            if !v.is_empty() {
                out.push(v);
            }
        }
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.len()));
    out.dedup();
    out
}

/// True when the background service is installed, by `sr install` or a distro package.
pub fn service_installed() -> bool {
    sr_install::service_installed(Path::new("/"))
}

fn legacy_service(layout: &sr_install::Layout) -> bool {
    let text = std::fs::read_to_string(&layout.unit).unwrap_or_default();
    text.contains("smart-routing daemon") || text.contains("/usr/lib/smart-routing")
}

pub fn facts(interfaces: Vec<sr_linux::model::Interface>, is_root: bool) -> Facts {
    let layout = sr_install::Layout::new(Path::new("/"));
    let (hash_v4, hash_v6) =
        sr_linux::sysctl::hash_policies(Path::new(sr_linux::sysctl::SYSTEM_ROOT));
    let config = service_config()
        .or_else(|| sr_config::Config::load(Path::new(sr_config::SYSTEM_PATH)).ok())
        .or_else(|| sr_config::Config::load(&sr_config::default_path()).ok())
        .unwrap_or_default();
    Facts {
        interfaces,
        is_root,
        legacy_scripts: !sr_install::legacy::find(std::path::Path::new("/")).is_empty(),
        legacy_service: legacy_service(&layout),
        ip_found: sr_install::distro::ip_installed(),
        has_systemd: std::path::Path::new("/run/systemd/system").exists(),
        service_installed: service_installed(),
        service_active: service_active(),
        config_found: sr_config::default_path().exists(),
        version: env!("CARGO_PKG_VERSION").into(),
        os: std::env::consts::OS.into(),
        hash_v4,
        hash_v6,
        service_version: service_version(),
        secrets: secrets(&config),
        vpn_mode: config.mode == sr_config::SharingMode::Vpn,
    }
}

/// Last lines of the service log; empty where `journalctl` is missing.
pub fn log_tail(lines: usize) -> String {
    Command::new("journalctl")
        .args([
            "-u",
            "smart-routing",
            "-n",
            &lines.to_string(),
            "--no-pager",
            "-o",
            "short",
        ])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}
