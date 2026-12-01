//! Health checks (pure, over `Facts`) and a support report with addresses removed.

pub mod collect;
pub mod redact;

use sr_linux::model::Interface;

/// Everything the checks need, gathered once by `collect::facts` or built by hand in tests.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub interfaces: Vec<Interface>,
    pub is_root: bool,
    pub service_installed: bool,
    pub service_active: Option<bool>,
    pub config_found: bool,
    pub version: String,
    pub os: String,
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
}

fn check(name: &'static str, level: Level, detail: &str, fix: &str) -> Check {
    Check {
        name,
        level,
        detail: detail.into(),
        fix: fix.into(),
    }
}

pub fn run_checks(f: &Facts) -> Vec<Check> {
    let usable = f
        .interfaces
        .iter()
        .filter(|i| i.candidate && i.is_up())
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
    out.push(if f.is_root {
        check(
            "Permissions",
            Level::Ok,
            "Running with route permissions.",
            "",
        )
    } else {
        check(
            "Permissions",
            Level::Warn,
            "Not running as root: routes cannot be changed from here.",
            "Install the background service: `sr install`.",
        )
    });
    out.push(match (f.service_installed, f.service_active) {
        (false, _) => check(
            "Background service",
            Level::Warn,
            "Not installed.",
            "Run `sudo sr install` once.",
        ),
        (true, Some(true)) => check(
            "Background service",
            Level::Ok,
            "Installed and running.",
            "",
        ),
        (true, Some(false)) => check(
            "Background service",
            Level::Fail,
            "Installed but stopped.",
            "Run `sudo systemctl restart smart-routing`.",
        ),
        (true, None) => check(
            "Background service",
            Level::Warn,
            "Installed; its state could not be read.",
            "",
        ),
    });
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
    redact::scrub(&s)
}

#[cfg(test)]
mod tests;
