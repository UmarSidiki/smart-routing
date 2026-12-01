//! `sr doctor`, `sr report` and `sr speedtest`.

use std::process::ExitCode;
use std::time::Duration;

use sr_diag::{collect, Check, Level};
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

pub fn doctor() -> ExitCode {
    let (_, checks) = gather();
    for c in &checks {
        let tag = match c.level {
            Level::Ok => "ok  ",
            Level::Warn => "warn",
            Level::Fail => "FAIL",
        };
        println!("[{tag}] {:<20} {}", c.name, c.detail);
        if !c.fix.is_empty() {
            println!("       -> {}", c.fix);
        }
    }
    if sr_diag::overall(&checks) == Level::Fail {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

pub fn report() -> ExitCode {
    let (facts, checks) = gather();
    print!(
        "{}",
        sr_diag::report(&facts, &checks, &collect::log_tail(60))
    );
    ExitCode::SUCCESS
}

pub fn speedtest(url: Option<&str>) -> ExitCode {
    let names: Vec<String> = sr_platform::host()
        .interfaces()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.candidate && i.is_up())
        .map(|i| i.name)
        .collect();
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
    let report = speedtest::run(
        &fetcher,
        &names,
        url.unwrap_or(speedtest::DEFAULT_URL),
        Duration::from_secs(6),
        &|label| eprintln!("testing {label} ..."),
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
