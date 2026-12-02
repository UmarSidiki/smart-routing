//! One snapshot and one set of commands for every front end. The service owns the engine; the
//! window and `sr` read [`Snapshot`] and send [`Request`] over a Unix socket, one JSON object per
//! line. Without the service the window runs an engine in-process and produces the same snapshot.

use serde::{Deserialize, Serialize};
use sr_config::{Config, SharingMode};
use sr_core::allowance::Period;
use sr_core::scheduler::{LinkState, SlotStats};
use sr_linux::model::{Interface, RoutePlan};

pub const DEFAULT_SOCKET: &str = "/run/smart-routing/control.sock";

/// How much one connection has carried in its current period.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AllowanceView {
    pub gb: f64,
    pub period: Period,
    pub used: u64,
    /// 0.0 (none used) to 1.0 (used up) and beyond.
    pub fraction: f64,
    /// New flows are refused until the period resets.
    pub blocked: bool,
}

/// One connection as the window and `sr` show it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkSnapshot {
    pub name: String,
    pub display_name: Option<String>,
    /// The network this connection is on (settings are keyed by it).
    pub network: Option<String>,
    pub color: Option<String>,
    pub product: Option<String>,
    pub wireless: bool,
    pub state: [LinkState; 2],
    pub weight: [f64; 2],
    pub peak: [f64; 2],
    pub present: bool,
    pub usable: bool,
    pub active: u32,
    pub total: u64,
    pub failed: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub rate_in: f64,
    pub rate_out: f64,
    pub limit_mbit: f64,
    pub phone: bool,
    pub cooling: bool,
    pub allowance: Option<AllowanceView>,
}

impl From<&SlotStats> for LinkSnapshot {
    fn from(s: &SlotStats) -> Self {
        Self {
            name: s.name.clone(),
            display_name: None,
            network: None,
            color: None,
            product: None,
            wireless: false,
            state: s.state,
            weight: s.weight,
            peak: s.peak,
            present: s.present,
            usable: s.usable,
            active: s.active,
            total: s.total,
            failed: s.failed,
            bytes_in: s.bytes_in,
            bytes_out: s.bytes_out,
            rate_in: s.rate_in,
            rate_out: s.rate_out,
            limit_mbit: s.limit_mbit,
            phone: s.phone,
            cooling: s.cooling,
            allowance: None,
        }
    }
}

/// Everything a front end needs for one frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// True when it came from the background service.
    pub service: bool,
    pub version: String,
    pub mode: SharingMode,
    /// True when traffic is really being shared right now.
    pub online: bool,
    pub proxy_listen: Option<String>,
    pub stats: Vec<LinkSnapshot>,
    pub interfaces: Vec<Interface>,
    pub plan: RoutePlan,
    pub error: Option<String>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            service: false,
            version: env!("CARGO_PKG_VERSION").into(),
            mode: SharingMode::default(),
            online: false,
            proxy_listen: None,
            stats: Vec::new(),
            interfaces: Vec::new(),
            plan: RoutePlan::default(),
            error: None,
        }
    }
}

impl Snapshot {
    pub fn from_parts(
        stats: &[SlotStats],
        plan: RoutePlan,
        interfaces: Vec<Interface>,
        error: Option<String>,
    ) -> Self {
        Self {
            stats: stats.iter().map(LinkSnapshot::from).collect(),
            plan,
            interfaces,
            error,
            ..Self::default()
        }
    }

    /// The names of connections the health check paused (from the plan).
    pub fn paused(&self) -> Vec<String> {
        self.plan.paused.clone()
    }

    /// The names of connections switched off (from the plan).
    pub fn switched_off(&self) -> Vec<String> {
        self.plan.switched_off.clone()
    }

    pub fn totals(&self) -> (f64, f64) {
        self.stats
            .iter()
            .filter(|s| s.present)
            .fold((0.0, 0.0), |(d, u), s| (d + s.rate_in, u + s.rate_out))
    }
}

/// The config as the socket may show it: proxy passwords are replaced by a list of names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConfigView {
    pub config: Config,
    /// Proxy names whose password is set but not sent.
    pub passwords: Vec<String>,
}

impl ConfigView {
    pub fn redacted(config: &Config) -> Self {
        let mut config = config.clone();
        let mut passwords = Vec::new();
        for proxy in &mut config.proxies {
            if proxy.pass.take().is_some() {
                passwords.push(proxy.name.clone());
            }
        }
        Self { config, passwords }
    }

    /// Put back passwords the client did not receive, matching proxies by name.
    pub fn merged(&self, previous: &Config) -> Config {
        let mut config = self.config.clone();
        for proxy in &mut config.proxies {
            if proxy.pass.is_none() && self.passwords.contains(&proxy.name) {
                proxy.pass = previous
                    .proxies
                    .iter()
                    .find(|p| p.name == proxy.name)
                    .and_then(|p| p.pass.clone());
            }
        }
        config
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Ping,
    Snapshot,
    GetConfig,
    SetConfig { config: ConfigView },
    SetShare { link: String, share: u32 },
    SetEnabled { link: String, enabled: bool },
    SetMode { mode: SharingMode },
    SetProxy { on: bool, listen: Option<String> },
    ResetUsage { link: String },
}

impl Request {
    /// Anyone may read; only root and listed users may change anything.
    pub fn changes_anything(&self) -> bool {
        !matches!(self, Self::Ping | Self::Snapshot | Self::GetConfig)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    pub error: Option<String>,
    pub message: Option<String>,
    pub snapshot: Option<Snapshot>,
    pub config: Option<ConfigView>,
}

impl Response {
    pub fn done() -> Self {
        Self {
            ok: true,
            ..Self::default()
        }
    }

    pub fn with_message(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: Some(message.into()),
            ..Self::default()
        }
    }

    pub fn with_snapshot(snapshot: Snapshot) -> Self {
        Self {
            ok: true,
            snapshot: Some(snapshot),
            ..Self::default()
        }
    }

    pub fn with_config(config: ConfigView) -> Self {
        Self {
            ok: true,
            config: Some(config),
            ..Self::default()
        }
    }

    pub fn fail(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(error.into()),
            ..Self::default()
        }
    }
}

#[cfg(unix)]
mod client {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::time::Duration;

    use super::{Request, Response, DEFAULT_SOCKET};

    fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A blocking client; cheap enough to call from the window each frame.
    #[derive(Clone)]
    pub struct Client {
        path: PathBuf,
        stream: Arc<Mutex<BufReader<UnixStream>>>,
    }

    impl Client {
        pub fn connect(path: &Path) -> std::io::Result<Self> {
            let stream = UnixStream::connect(path)?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            stream.set_write_timeout(Some(Duration::from_secs(3)))?;
            Ok(Self {
                path: path.to_owned(),
                stream: Arc::new(Mutex::new(BufReader::new(stream))),
            })
        }

        fn reconnect(&self) -> std::io::Result<()> {
            let stream = UnixStream::connect(&self.path)?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            stream.set_write_timeout(Some(Duration::from_secs(3)))?;
            *lock(&self.stream) = BufReader::new(stream);
            Ok(())
        }

        /// The running service, if there is one.
        pub fn connect_default() -> Option<Self> {
            Self::connect(Path::new(DEFAULT_SOCKET)).ok()
        }

        pub fn call(&self, request: &Request) -> std::io::Result<Response> {
            match self.call_once(request) {
                Ok(reply) => Ok(reply),
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => Err(e),
                Err(_) => {
                    // The service restarted and the old socket is gone; reconnect once.
                    self.reconnect()?;
                    self.call_once(request)
                }
            }
        }

        fn call_once(&self, request: &Request) -> std::io::Result<Response> {
            let mut line = serde_json::to_vec(request)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            line.push(b'\n');
            let mut stream = lock(&self.stream);
            stream.get_mut().write_all(&line)?;
            stream.get_mut().flush()?;
            let mut reply = String::new();
            stream.read_line(&mut reply)?;
            if reply.trim().is_empty() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "the service closed the connection",
                ));
            }
            serde_json::from_str(&reply)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        }
    }
}

#[cfg(not(unix))]
mod client {
    use std::path::Path;

    use super::{Request, Response};

    /// The control socket exists only on Unix; elsewhere the window runs the engine in-process.
    #[derive(Clone)]
    pub struct Client;

    impl Client {
        pub fn connect(_: &Path) -> std::io::Result<Self> {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "the control socket is Unix-only",
            ))
        }

        pub fn connect_default() -> Option<Self> {
            None
        }

        pub fn call(&self, _: &Request) -> std::io::Result<Response> {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "the control socket is Unix-only",
            ))
        }
    }
}

pub use client::Client;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_requests_and_replies_round_trip() {
        let req = Request::SetShare {
            link: "wlan0".into(),
            share: 3,
        };
        let text = serde_json::to_string(&req).unwrap();
        assert!(text.contains("\"cmd\":\"set_share\""));
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), req);
        let reply = Response::with_message("saved");
        let text = serde_json::to_string(&reply).unwrap();
        assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), reply);
    }

    #[test]
    fn reads_do_not_need_root_but_changes_do() {
        assert!(!Request::Ping.changes_anything());
        assert!(!Request::Snapshot.changes_anything());
        assert!(!Request::GetConfig.changes_anything());
        assert!(Request::SetMode {
            mode: SharingMode::Off
        }
        .changes_anything());
    }

    #[test]
    fn config_view_hides_passwords_and_puts_them_back() {
        let mut config = Config::default();
        config.proxies.push(sr_config::ProxyConfig {
            name: "phone".into(),
            kind: sr_config::ProxyKind::Socks5,
            networks: Vec::new(),
            port: 1080,
            addr: Some("10.0.0.2:1080".parse().unwrap()),
            user: None,
            pass: Some("secret".into()),
            via: None,
        });
        let view = ConfigView::redacted(&config);
        assert!(view.config.proxies[0].pass.is_none());
        assert_eq!(view.passwords, ["phone"]);
        let merged = view.merged(&config);
        assert_eq!(merged.proxies[0].pass.as_deref(), Some("secret"));
    }

    #[cfg(unix)]
    #[test]
    fn a_client_talks_to_a_socket_server() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;

        let dir = std::env::temp_dir().join(format!("sr-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("control.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            // First connection answers once then closes, like a service restart. The client must
            // reconnect for the second call.
            for _ in 0..2 {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let req: Request = serde_json::from_str(&line).unwrap();
                assert_eq!(req, Request::Ping);
                let mut stream = stream;
                stream
                    .write_all(b"{\"ok\":true,\"message\":\"pong\"}\n")
                    .unwrap();
            }
        });
        let client = Client::connect(&path).unwrap();
        for _ in 0..2 {
            let reply = client.call(&Request::Ping).unwrap();
            assert!(reply.ok);
            assert_eq!(reply.message.as_deref(), Some("pong"));
        }
        std::fs::remove_dir_all(dir).ok();
    }
}
