//! `sr` — Rust command line for Smart Routing.
//!
//! `links`, `plan`: read-only. `apply [--dry-run]`: one round now (root to change routes).
//! `download URL [-o FILE] [--links a,b]`: fetch one file over several links at once.
//! `daemon`: keep routes up to date on network changes and health results (root).

mod diag;

use std::collections::HashSet;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use sr_core::clock::SystemClock;
use sr_daemon::engine::{Engine, Round};
use sr_daemon::service;
use sr_dl::fetch::HttpFetcher;
use sr_dl::run::{self, Options};
use sr_linux::plan;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    if flag("--version") {
        println!("sr {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let json = flag("--json");
    match args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(String::as_str)
    {
        Some("links") => links(json),
        Some("plan") => round(json, false),
        Some("apply") => round(json, !flag("--dry-run")),
        Some("download") => download(&args),
        Some("proxy") => proxy(&args),
        Some("install") => install(),
        Some("uninstall") => uninstall(),
        Some("cleanup") => cleanup(),
        Some("on") => set_mode(sr_config::SharingMode::Route),
        Some("off") => set_mode(sr_config::SharingMode::Off),
        Some("mode") => mode(&args),
        Some("status") => status(json),
        Some("set-share") => set_share(&args),
        Some("config") => show_config(),
        Some("apps") => apps(),
        Some("doctor") => diag::doctor(flag("--fix")),
        Some("report") => diag::report(),
        Some("scan") => diag::scan(),
        Some("disable-legacy") => diag::disable_legacy(),
        Some("speedtest") => diag::speedtest(
            args.iter()
                .skip(1)
                .find(|a| a.starts_with("http"))
                .map(String::as_str),
            value_of(&args, "--links"),
        ),
        Some("daemon") => match service::run_forever(&|m| eprintln!("smart-routing: {m}")) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => fail(&e),
        },
        _ => {
            eprintln!("usage: sr <links|plan|apply [--dry-run]|download URL [-o FILE] [--links a,b]|proxy [--listen ADDR]|on|off|mode vpn|routes|scan|install|uninstall|cleanup|status|set-share LINK N|config|apps|doctor [--fix]|report|speedtest [URL] [--links a,b]|daemon> [--json]");
            ExitCode::from(2)
        }
    }
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::FAILURE
}

fn links(json: bool) -> ExitCode {
    let links = host_links();
    if json {
        println!("{}", serde_json::to_string(&links).expect("serialize"));
    } else {
        for i in &links {
            println!("{:<10} {:<8} {}", i.name, i.state, i.ipv4.join(","));
        }
    }
    ExitCode::SUCCESS
}

fn round(json: bool, apply: bool) -> ExitCode {
    if apply && !service::is_root() {
        return fail("applying routes needs root (use --dry-run to preview)");
    }
    let mut engine = Engine::new(Arc::new(SystemClock::new()), 1);
    let result = service::run_once(&mut engine, apply, None);
    let Round { plan, commands, .. } = match result {
        Ok(r) => r,
        Err(e) => return fail(&e),
    };
    if json {
        println!(
            "{}",
            serde_json::json!({ "plan": plan, "commands": commands, "applied": apply })
        );
    } else {
        commands.iter().for_each(|c| println!("ip {}", c.join(" ")));
        plan.warnings.iter().for_each(|w| eprintln!("warning: {w}"));
    }
    ExitCode::SUCCESS
}

fn value_of<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn download(args: &[String]) -> ExitCode {
    let Some(url) = args.iter().skip(1).find(|a| a.starts_with("http")) else {
        return fail("usage: sr download URL [-o FILE] [--links a,b]");
    };
    let links: Vec<String> = match value_of(args, "--links") {
        Some(l) => l.split(',').map(str::to_owned).collect(),
        None => {
            let p = plan::build(
                &host_links(),
                &service::load_weights(&service::load_config(&|m| eprintln!("smart-routing: {m}"))),
                &HashSet::new(),
                false,
                sr_core::scheduler::V6Mode::Auto,
            );
            p.uplinks.into_iter().map(|u| u.name).collect()
        }
    };
    let dest = value_of(args, "-o").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(
            url.split(['?', '#'])
                .next()
                .and_then(|u| u.rsplit('/').next())
                .filter(|n| !n.is_empty())
                .unwrap_or("download.bin"),
        )
    });
    let fetcher = match HttpFetcher::new(&links.iter().cloned().map(Some).collect::<Vec<_>>()) {
        Ok(f) => f,
        Err(e) => return fail(&e.to_string()),
    };
    eprintln!("downloading over: {}", links.join(", "));
    let last_tenth = AtomicU64::new(u64::MAX);
    let progress = |done: u64, total: u64| {
        let tenth = done * 1000 / total.max(1);
        if last_tenth.swap(tenth, Ordering::Relaxed) / 10 != tenth / 10 {
            eprint!(
                "\r{:>3}%  {:.1}/{:.1} MB ",
                tenth / 10,
                done as f64 / 1e6,
                total as f64 / 1e6
            );
        }
    };
    match run::download(
        &fetcher,
        url,
        &dest,
        &links,
        None,
        &Options::default(),
        &progress,
    ) {
        Ok(s) => {
            eprintln!();
            for (name, bytes) in links.iter().zip(&s.per_link) {
                eprintln!("  {name}: {:.1} MB", *bytes as f64 / 1e6);
            }
            eprintln!(
                "saved {} ({:.1} MB in {:.1}s, {:.1} Mbit/s)",
                dest.display(),
                s.bytes as f64 / 1e6,
                s.secs,
                s.bytes as f64 * 8.0 / 1e6 / s.secs.max(0.001)
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!();
            fail(&e)
        }
    }
}

/// SOCKS5 proxy on a local port; needs no root. Browsers pointed at it use every link at once.
fn proxy(args: &[String]) -> ExitCode {
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::time::Duration;

    use sr_core::clock::SystemClock;
    use sr_proxy::{dial::PlatformDialer, server::Proxy};

    const REFRESH: Duration = Duration::from_secs(2);
    let config = service::load_config(&|m| eprintln!("smart-routing: {m}"));
    let listen = value_of(args, "--listen").unwrap_or(&config.proxy_listen);
    let listener = match TcpListener::bind(listen) {
        Ok(l) => l,
        Err(e) => return fail(&format!("cannot listen on {listen}: {e}")),
    };
    let mut engine = Engine::new(Arc::new(SystemClock::new()), 0x5eed);
    let scheduler = Arc::clone(&engine.scheduler);
    let pinned = Arc::clone(&engine.pinned);
    let upstreams = Arc::clone(&engine.upstreams);
    if let Err(e) = service::run_once(&mut engine, false, None) {
        return fail(&e);
    }
    std::thread::spawn(move || loop {
        std::thread::sleep(REFRESH);
        engine.tick(REFRESH.as_secs_f64());
        if let Err(e) = service::run_once(&mut engine, false, None) {
            eprintln!("smart-routing: refresh failed: {e}");
        }
    });
    eprintln!("smart-routing: SOCKS5 proxy on {listen}");
    let proxy = Arc::new(Proxy::new(
        scheduler,
        Arc::new(PlatformDialer::new(pinned, upstreams)),
        Duration::from_secs(8),
    ));
    proxy.serve(listener);
    ExitCode::SUCCESS
}

/// Put normal routing back: remove our route, the IPv6 blocks and our adapters, and restore the
/// kernel settings the service changed. Runs after the service stops (systemd `ExecStopPost`).
fn cleanup() -> ExitCode {
    if !cfg!(target_os = "linux") {
        return fail("cleanup is Linux-only");
    }
    if !service::is_root() {
        return fail("cleanup needs root (run with sudo)");
    }
    for args in sr_linux::route_cmd::cleanup_commands() {
        let _ = std::process::Command::new("ip")
            .args(&args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    match sr_linux::sysctl::restore(
        std::path::Path::new(sr_linux::sysctl::SYSTEM_ROOT),
        std::path::Path::new(sr_linux::sysctl::BACKUP),
    ) {
        Ok(n) => println!("Routing is back to normal; {n} kernel setting(s) restored."),
        Err(e) => println!("Routing is back to normal; kernel settings not restored: {e}"),
    }
    ExitCode::SUCCESS
}

fn client() -> Option<sr_api::Client> {
    sr_api::Client::connect_default()
}

fn reply_error(reply: &sr_api::Response) -> Option<String> {
    (!reply.ok).then(|| {
        reply
            .error
            .clone()
            .unwrap_or_else(|| "the service refused the request".into())
    })
}

fn print_snapshot(snap: &sr_api::Snapshot, json: bool) -> ExitCode {
    if json {
        println!("{}", serde_json::to_string(snap).expect("serialize"));
        return ExitCode::SUCCESS;
    }
    if let Some(e) = &snap.error {
        eprintln!("warning: {e}");
    }
    println!(
        "{:<12} {:<10} {:<8} {:>7} {:>8} {:>6}  USE",
        "LINK", "NAME", "STATE", "WEIGHT", "LIMIT", "FLOWS"
    );
    for s in snap.stats.iter().filter(|s| s.present) {
        let limit = if s.limit_mbit > 0.0 {
            format!("{} Mbit", s.limit_mbit)
        } else {
            "none".into()
        };
        println!(
            "{:<12} {:<10} {:<8} {:>7.2} {:>8} {:>6}  {}",
            s.name,
            s.display_name.as_deref().unwrap_or(&s.name),
            format!("{:?}", s.state[0]),
            s.weight[0],
            limit,
            s.active,
            if s.usable { "yes" } else { "no" }
        );
    }
    ExitCode::SUCCESS
}

/// The service's live view when it runs; a fresh one-round engine otherwise.
fn status(json: bool) -> ExitCode {
    if let Some(client) = client() {
        if let Ok(reply) = client.call(&sr_api::Request::Snapshot) {
            if let Some(snap) = reply.snapshot.filter(|_| reply.ok) {
                return print_snapshot(&snap, json);
            }
        }
    }
    let mut engine = Engine::new(Arc::new(SystemClock::new()), 1);
    if let Err(e) = service::run_once(&mut engine, false, None) {
        return fail(&e);
    }
    let stats = engine
        .scheduler
        .lock()
        .map(|s| s.snapshot())
        .unwrap_or_default();
    let mut snap = sr_api::Snapshot::from_parts(&stats, Default::default(), Vec::new(), None);
    snap.service = false;
    print_snapshot(&snap, json)
}

fn set_share(args: &[String]) -> ExitCode {
    let (Some(link), Some(share)) = (args.get(1), args.get(2).and_then(|n| n.parse::<u32>().ok()))
    else {
        return fail("usage: sr set-share LINK N   (0 turns the link off)");
    };
    if let Some(client) = client() {
        match client.call(&sr_api::Request::SetShare {
            link: link.clone(),
            share,
        }) {
            Ok(reply) => match reply_error(&reply) {
                Some(e) => return fail(&e),
                None => {
                    println!("{link}: share {share} saved by the service");
                    return ExitCode::SUCCESS;
                }
            },
            Err(e) => eprintln!("warning: the service did not answer ({e}); writing the file"),
        }
    }
    let path = sr_config::default_path();
    let mut config = match sr_config::Config::load(&path) {
        Ok(c) => c,
        Err(e) => return fail(&e.to_string()),
    };
    config.set_share(link, share);
    match config.save(&path) {
        Ok(()) => {
            println!("{link}: share {share} saved to {}", path.display());
            ExitCode::SUCCESS
        }
        Err(e) => fail(&format!("cannot write {}: {e}", path.display())),
    }
}

fn show_config() -> ExitCode {
    if let Some(client) = client() {
        if let Ok(reply) = client.call(&sr_api::Request::GetConfig) {
            if let Some(view) = reply.config.filter(|_| reply.ok) {
                println!("# {}", sr_api::DEFAULT_SOCKET);
                print!("{}", view.config.to_toml().unwrap_or_default());
                return ExitCode::SUCCESS;
            }
        }
    }
    let path = sr_config::default_path();
    match sr_config::Config::load(&path) {
        Ok(c) => {
            println!("# {}", path.display());
            print!("{}", c.to_toml().unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e.to_string()),
    }
}

/// App rules from the running service or the config file.
fn apps() -> ExitCode {
    let config = if let Some(client) = client() {
        client
            .call(&sr_api::Request::GetConfig)
            .ok()
            .and_then(|r| r.config)
            .map(|v| v.config)
    } else {
        sr_config::Config::load(&service::config_path()).ok()
    };
    let Some(config) = config else {
        return fail("cannot read the settings");
    };
    if config.apps.is_empty() {
        println!("No app rules yet. Apps without a rule use every connection.");
        return ExitCode::SUCCESS;
    }
    for rule in &config.apps {
        let connections = if rule.connections.is_empty() {
            "every connection".to_owned()
        } else {
            rule.connections.join(", ")
        };
        let backup = rule
            .backup
            .as_deref()
            .map_or_else(String::new, |b| format!(", backup {b}"));
        let cap = if rule.limit_mbit > 0.0 {
            format!(", cap {:.0} Mbit/s", rule.limit_mbit)
        } else {
            String::new()
        };
        println!("{}: {connections}{backup}{cap}", rule.id);
    }
    ExitCode::SUCCESS
}

/// `sr mode vpn|routes|off`; `sr on` and `sr off` are the short forms.
fn mode(args: &[String]) -> ExitCode {
    let wanted = args
        .iter()
        .skip(1)
        .find(|a| !a.starts_with("--"))
        .map(String::as_str);
    let mode = match wanted {
        Some("vpn") => sr_config::SharingMode::Vpn,
        Some("route" | "routes") => sr_config::SharingMode::Route,
        Some("off") => sr_config::SharingMode::Off,
        _ => return fail("usage: sr mode vpn|routes|off"),
    };
    set_mode(mode)
}

fn set_mode(mode: sr_config::SharingMode) -> ExitCode {
    if let Some(client) = client() {
        if let Ok(reply) = client.call(&sr_api::Request::SetMode { mode }) {
            match reply_error(&reply) {
                Some(e) => return fail(&e),
                None => {
                    println!("Sharing: {}", mode.label());
                    return ExitCode::SUCCESS;
                }
            }
        }
    }
    let path = service::config_path();
    let mut config = match sr_config::Config::load(&path) {
        Ok(c) => c,
        Err(e) => return fail(&e.to_string()),
    };
    config.mode = mode;
    match config.save(&path) {
        Ok(()) => {
            println!("Sharing: {} (saved to {})", mode.label(), path.display());
            ExitCode::SUCCESS
        }
        Err(e) => fail(&format!("cannot write {}: {e}", path.display())),
    }
}

fn require_root() -> Option<ExitCode> {
    if !cfg!(target_os = "linux") {
        return Some(fail("install is Linux-only; on this OS run `sr proxy`"));
    }
    (!service::is_root()).then(|| fail("this needs root (run with sudo)"))
}

/// Install the binaries next to this one system-wide and start the service.
fn install() -> ExitCode {
    use sr_install::{distro, install, SERVICE};

    if let Some(code) = require_root() {
        return code;
    }
    if !distro::ip_installed() {
        let hint = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|t| distro::detect(&t))
            .map_or(
                "install iproute2 with your package manager".to_owned(),
                |pm| pm.install_iproute().to_owned(),
            );
        return fail(&format!("`ip` (iproute2) is missing: {hint}"));
    }
    let from = match std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
    {
        Some(d) => d,
        None => return fail("cannot locate the running binary"),
    };
    let uid = std::env::var("SUDO_UID")
        .or_else(|_| std::env::var("PKEXEC_UID"))
        .ok()
        .and_then(|u| u.parse::<u32>().ok());
    let user = std::env::var("SUDO_USER").ok().filter(|u| u != "root");
    let user_config = uid
        .and_then(home_of)
        .map(|home| home.join(".config/smart-routing/config.toml"));
    let layout = match install(
        std::path::Path::new("/"),
        &from,
        uid,
        user_config.as_deref(),
    ) {
        Ok(l) => l,
        Err(e) => return fail(&format!("install failed: {e}")),
    };
    if let Some(name) = &user {
        println!("settings from {name}'s own config are used on first install");
    }
    println!("installed to {}", layout.bin_dir.display());
    if let Ok(moved) = sr_install::legacy::disable(std::path::Path::new("/")) {
        for f in moved {
            println!("moved old script aside: {}", f.display());
        }
    }
    systemctl(&["daemon-reload"]);
    systemctl(&["enable", SERVICE]);
    // Restart, not just enable: an older daemon may already hold the unit's name.
    systemctl(&["restart", SERVICE]);
    ExitCode::SUCCESS
}

fn uninstall() -> ExitCode {
    if let Some(code) = require_root() {
        return code;
    }
    systemctl(&["disable", "--now", sr_install::SERVICE]);
    match sr_install::uninstall(std::path::Path::new("/")) {
        Ok(removed) => {
            removed
                .iter()
                .for_each(|f| println!("removed {}", f.display()));
            systemctl(&["daemon-reload"]);
            println!("config kept in /etc/smart-routing");
            ExitCode::SUCCESS
        }
        Err(e) => fail(&format!("uninstall failed: {e}")),
    }
}

/// Systemd is optional (Alpine, Void): report a failure but keep going.
fn systemctl(args: &[&str]) {
    match std::process::Command::new("systemctl").args(args).status() {
        Ok(s) if s.success() => {}
        _ => eprintln!(
            "warning: `systemctl {}` did not succeed; start `sr daemon` with your init system",
            args.join(" ")
        ),
    }
}

/// The home directory of a uid from /etc/passwd, for migrating a user's settings.
fn home_of(uid: u32) -> Option<std::path::PathBuf> {
    std::fs::read_to_string("/etc/passwd")
        .ok()?
        .lines()
        .find_map(|line| {
            let mut fields = line.split(':');
            let _name = fields.next()?;
            let _password = fields.next()?;
            let id = fields.next()?.parse::<u32>().ok()?;
            let _gid = fields.next()?;
            let _gecos = fields.next()?;
            let home = fields.next()?;
            (id == uid && !home.is_empty()).then(|| std::path::PathBuf::from(home))
        })
}

fn host_links() -> Vec<sr_linux::model::Interface> {
    sr_platform::host().interfaces().unwrap_or_default()
}
