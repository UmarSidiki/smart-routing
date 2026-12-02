//! Health checks (pure, over `Facts`) and a support report with addresses removed.

pub mod collect;
pub mod fix;
pub mod redact;

pub use fix::Fix;

use sr_linux::model::Interface;

/// Everything the checks need, gathered once by `collect::facts` or built by hand in tests.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub interfaces: Vec<Interface>,
    pub is_root: bool,
    pub legacy_scripts: bool,
    /// The installed unit still runs an older (non-Rust) daemon.
    pub legacy_service: bool,
    pub ip_found: bool,
    pub has_systemd: bool,
    pub service_installed: bool,
    pub service_active: Option<bool>,
    pub config_found: bool,
    pub version: String,
    pub os: String,
    /// `net.ipv4.fib_multipath_hash_policy` and its IPv6 twin, as read from `/proc/sys`.
    pub hash_v4: Option<String>,
    pub hash_v6: Option<String>,
    /// The version the running service reported, if it is reachable.
    pub service_version: Option<String>,
    /// Names and paths that must never appear in a support report.
    pub secrets: Vec<String>,
    /// The config's sharing mode is VPN.
    pub vpn_mode: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub name: &'static str,
    pub level: Level,
    pub detail: String,
    /// What the person can do about it; empty when fine.
    pub fix: String,
    /// A fix the app can apply itself; `None` when it needs the person.
    pub action: Option<Fix>,
}

fn check(name: &'static str, level: Level, detail: &str, fix: &str) -> Check {
    Check {
        name,
        level,
        detail: detail.into(),
        fix: fix.into(),
        action: None,
    }
}

fn fixable(mut c: Check, action: Fix) -> Check {
    c.action = Some(action);
    c
}

pub fn run_checks(f: &Facts) -> Vec<Check> {
    let usable = f
        .interfaces
        .iter()
        .filter(|i| i.candidate && i.is_up() && !i.ipv4.is_empty())
        .count();
    let with_gateway = f
        .interfaces
        .iter()
        .filter(|i| i.candidate && i.is_up() && i.gateway.is_some())
        .count();
    let mut out = Vec::new();
    out.push(match usable {
        0 => check(
            "Connections",
            Level::Fail,
            "No internet connection is up.",
            "Connect Wi-Fi, plug in Ethernet or tether a phone.",
        ),
        1 => check(
            "Connections",
            Level::Warn,
            "Only one connection is up, so there is nothing to combine.",
            "Connect a second one (Wi-Fi + Ethernet, or a tethered phone).",
        ),
        n => check(
            "Connections",
            Level::Ok,
            &format!("{n} connections are up."),
            "",
        ),
    });
    out.push(if usable > with_gateway {
        check(
            "Gateways",
            Level::Warn,
            "A connection has no gateway, so it cannot carry traffic.",
            "Reconnect it; its router must hand out a default gateway.",
        )
    } else {
        check("Gateways", Level::Ok, "Every connection has a gateway.", "")
    });
    if f.os == "linux" {
        out.extend(linux_checks(f));
    }
    out.push(if f.config_found {
        check("Settings file", Level::Ok, "Found.", "")
    } else {
        check(
            "Settings file",
            Level::Warn,
            "None yet; defaults are used.",
            "Change a setting once to create it.",
        )
    });
    out
}

/// Checks that only apply where Linux routes carry the traffic.
fn linux_checks(f: &Facts) -> Vec<Check> {
    let mut out = Vec::new();
    if f.legacy_scripts {
        out.push(fixable(
            check(
                "Old version",
                Level::Fail,
                "An older version is still installed and can change your routes or start its own tunnel.",
                "Move it aside (kept in /etc/smart-routing/legacy).",
            ),
            Fix::DisableLegacy,
        ));
    }
    if f.legacy_service {
        out.push(fixable(
            check(
                "Old service",
                Level::Fail,
                "An older version is installed as the background service and is still changing your routes.",
                "Install this version over it; `sudo sr install` replaces the unit and restarts it.",
            ),
            Fix::InstallService,
        ));
    }
    out.push(if f.ip_found {
        check(
            "Routing tool",
            Level::Ok,
            "`ip` (iproute2) is installed.",
            "",
        )
    } else {
        fixable(
            check(
                "Routing tool",
                Level::Fail,
                "`ip` (iproute2) is missing, so routes cannot be set.",
                "Install iproute2 with your package manager.",
            ),
            Fix::InstallIproute,
        )
    });
    if !f.has_systemd {
        out.push(check(
            "Init system",
            Level::Warn,
            "systemd was not found, so the background service cannot be installed here.",
            "Start `sr daemon` from your init system (OpenRC, runit, s6) as root.",
        ));
        return out;
    }
    out.push(if f.is_root || f.service_active == Some(true) {
        check(
            "Permissions",
            Level::Ok,
            "Routes are handled with root rights.",
            "",
        )
    } else {
        fixable(
            check(
                "Permissions",
                Level::Warn,
                "Not running as root and no background service: routes cannot be changed.",
                "Install and start the background service.",
            ),
            if f.service_installed {
                Fix::StartService
            } else {
                Fix::InstallService
            },
        )
    });
    out.push(match (f.service_installed, f.service_active) {
        (false, _) => fixable(
            check(
                "Background service",
                Level::Warn,
                "Not installed.",
                "Run `sudo sr install` once.",
            ),
            Fix::InstallService,
        ),
        (true, Some(true)) => check(
            "Background service",
            Level::Ok,
            "Installed and running.",
            "",
        ),
        (true, Some(false)) => fixable(
            check(
                "Background service",
                Level::Fail,
                "Installed but stopped.",
                "Run `sudo systemctl restart smart-routing`.",
            ),
            Fix::StartService,
        ),
        (true, None) => fixable(
            check(
                "Background service",
                Level::Warn,
                "Installed; its state could not be read.",
                "Restart it with `sudo systemctl restart smart-routing`.",
            ),
            Fix::RestartService,
        ),
    });
    if f.vpn_mode {
        let adapter = f.interfaces.iter().any(|i| i.name == "sr0");
        out.push(if adapter {
            check(
                "VPN adapter",
                Level::Ok,
                "The virtual adapter sr0 is up.",
                "",
            )
        } else {
            fixable(
                check(
                    "VPN adapter",
                    Level::Fail,
                    "VPN mode is on but sr0 is missing, so apps keep using one link.",
                    "Restart the background service with `sudo systemctl restart smart-routing`.",
                ),
                if f.service_installed {
                    Fix::RestartService
                } else {
                    Fix::InstallService
                },
            )
        });
        if f.interfaces.iter().any(|i| {
            i.name != "sr0" && (i.tun || i.name.starts_with("wg") || i.name == "tailscale0")
        }) {
            out.push(check(
                "Other VPN",
                Level::Warn,
                "Another VPN adapter is active. Two VPNs can fight over the default route.",
                "Turn the other VPN off while sharing, or use Route mode.",
            ));
        }
    }
    if f.service_installed {
        out.push(match &f.service_version {
            Some(v) if *v == f.version => check(
                "Service version",
                Level::Ok,
                "The window and the service are the same version.",
                "",
            ),
            Some(v) => fixable(
                check(
                    "Service version",
                    Level::Warn,
                    &format!("The window is {} but the service is {v}.", f.version),
                    "Reinstall with `sudo sr install` so both match.",
                ),
                Fix::InstallService,
            ),
            None => fixable(
                check(
                    "Service version",
                    Level::Warn,
                    "The running service did not report its version.",
                    "Restart it with `sudo systemctl restart smart-routing`.",
                ),
                Fix::RestartService,
            ),
        });
        if !f.vpn_mode {
            let both = f.hash_v4.as_deref() == Some("1") && f.hash_v6.as_deref() == Some("1");
            out.push(if both {
                check(
                    "Multipath hashing",
                    Level::Ok,
                    "Every connection to one server can use a different connection.",
                    "",
                )
            } else {
                fixable(
                    check(
                        "Multipath hashing",
                        Level::Warn,
                        "Off: every connection to one server uses the same link.",
                        "Restart the background service; it sets the kernel policy when route mode starts.",
                    ),
                    Fix::RestartService,
                )
            });
        }
    }
    out
}

/// The worst level among the checks.
pub fn overall(checks: &[Check]) -> Level {
    checks
        .iter()
        .map(|c| c.level)
        .fold(Level::Ok, |a, b| match (a, b) {
            (Level::Fail, _) | (_, Level::Fail) => Level::Fail,
            (Level::Warn, _) | (_, Level::Warn) => Level::Warn,
            _ => Level::Ok,
        })
}

/// Plain-text report, safe to paste into a bug report: addresses are masked.
pub fn report(f: &Facts, checks: &[Check], log_tail: &str) -> String {
    let mut s = format!("Smart Routing {} on {}\n\n== Checks ==\n", f.version, f.os);
    for c in checks {
        let tag = match c.level {
            Level::Ok => "OK  ",
            Level::Warn => "WARN",
            Level::Fail => "FAIL",
        };
        s.push_str(&format!("[{tag}] {}: {}\n", c.name, c.detail));
        if !c.fix.is_empty() {
            s.push_str(&format!("       fix: {}\n", c.fix));
        }
    }
    s.push_str("\n== Connections ==\n");
    for i in &f.interfaces {
        s.push_str(&format!(
            "{} state={} candidate={} gateway={} v4={} v6={}\n",
            i.name,
            i.state,
            i.candidate,
            i.gateway.is_some(),
            i.ipv4.len(),
            i.ipv6.len()
        ));
    }
    s.push_str("\n== Recent log ==\n");
    s.push_str(log_tail);
    redact::scrub_with(&s, &f.secrets)
}

#[cfg(test)]
mod tests;
