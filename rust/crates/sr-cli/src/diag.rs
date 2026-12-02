//! `sr doctor`, `sr report` and `sr speedtest`.

use std::process::ExitCode;
use std::time::Duration;

use sr_diag::{collect, Check, Fix, Level};
use sr_dl::fetch::HttpFetcher;
use sr_dl::speedtest;

fn gather() -> (sr_diag::Facts, Vec<Check>) {
    let facts = collect::facts(
        sr_platform::host().interfaces().unwrap_or_default(),
        sr_platform::is_root(),
    );
    let checks = sr_diag::run_checks(&facts);
    (facts, checks)
}

fn print_checks(checks: &[Check]) {
    for c in checks {
        let tag = match c.level {
            Level::Ok => "ok  ",
            Level::Warn => "warn",
            Level::Fail => "FAIL",
        };
        println!("[{tag}] {:<20} {}", c.name, c.detail);
        if !c.fix.is_empty() {
            println!("       what to do: {}", c.fix);
        }
        if let Some(action) = c.action {
            println!("       fix automatically: {}", action.label());
        }
    }
}

fn finish(checks: &[Check]) -> ExitCode {
    if sr_diag::overall(checks) == Level::Fail {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

pub fn doctor(fix: bool) -> ExitCode {
    let (_, checks) = gather();
    print_checks(&checks);
    if !fix {
        return finish(&checks);
    }
    let mut fixes: Vec<Fix> = Vec::new();
    for action in checks.iter().filter_map(|c| c.action) {
        if !fixes.contains(&action) {
            fixes.push(action);
        }
    }
    if fixes.is_empty() {
        println!("\nNothing can be fixed automatically. Follow the \"what to do\" lines above.");
        return finish(&checks);
    }
    println!("\nFixing {} problem(s)…", fixes.len());
    for action in fixes {
        match sr_diag::fix::apply(action) {
            Ok(text) => println!("  {text}"),
            Err(e) => println!("  {}: {e}", action.label()),
        }
    }
    let (_, after) = gather();
    println!("\nAfter fixing:");
    print_checks(&after);
    finish(&after)
}

pub fn report() -> ExitCode {
    let (facts, checks) = gather();
    print!(
        "{}",
        sr_diag::report(&facts, &checks, &collect::log_tail(60))
    );
    ExitCode::SUCCESS
}

pub fn speedtest(url: Option<&str>, links: Option<&str>) -> ExitCode {
    let names: Vec<String> = match links {
        Some(list) => list
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        None => sr_platform::host()
            .interfaces()
            .unwrap_or_default()
            .into_iter()
            .filter(|i| i.candidate && i.is_up())
            .map(|i| i.name)
            .collect(),
    };
    if names.is_empty() {
        eprintln!("error: no connection is up");
        return ExitCode::FAILURE;
    }
    let fetcher = match HttpFetcher::new(&names.iter().cloned().map(Some).collect::<Vec<_>>()) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    // `--url` tests that file alone; otherwise the built-in list, with its fallback.
    let urls: Vec<&str> = url.map_or_else(|| speedtest::URLS.to_vec(), |u| vec![u]);
    let report = speedtest::run(
        &fetcher,
        &names,
        &urls,
        Duration::from_secs(6),
        &std::sync::atomic::AtomicBool::new(false),
        &|label| eprintln!("testing {label} ..."),
        &|_, _| {},
    );
    for (name, r) in &report.per_link {
        match r {
            Ok(m) => println!("{name:<10} {m:>8.1} Mbit/s"),
            Err(e) => println!("{name:<10} failed: {e}"),
        }
    }
    match report.combined {
        Ok(m) => println!("{:<10} {m:>8.1} Mbit/s", "combined"),
        Err(e) => println!("combined   failed: {e}"),
    }
    ExitCode::SUCCESS
}

/// Look for a phone proxy on every connection's gateway. Reports only.
pub fn scan() -> ExitCode {
    let pinned = sr_platform::Pinned::new(sr_platform::host());
    let links = pinned.platform().interfaces().unwrap_or_default();
    let found = sr_proxy::discover::scan(&links, &|l, a, t| pinned.dial(l, a, t));
    if found.is_empty() {
        println!("no proxy answered on any connection");
    }
    for f in &found {
        let where_ = f.network.as_deref().unwrap_or(&f.link);
        println!(
            "{} ({where_}): {} proxy at {}",
            f.link,
            f.kind.label(),
            f.addr
        );
    }
    ExitCode::SUCCESS
}

/// Move an earlier version's route scripts aside. Needs root.
pub fn disable_legacy() -> ExitCode {
    if !sr_platform::is_root() {
        eprintln!("error: this needs root (run with sudo)");
        return ExitCode::FAILURE;
    }
    match sr_install::legacy::disable(std::path::Path::new("/")) {
        Ok(moved) => {
            println!("moved {} old script(s) aside", moved.len());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
