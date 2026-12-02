//! The service's local control socket: newline-delimited JSON on
//! `/run/smart-routing/control.sock` (0666). Anyone may read status and config; changes come from
//! root or from users listed in `/etc/smart-routing/users`, and the peer's uid is read from the
//! socket itself, never from the message.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use sr_api::{ConfigView, Request, Response, Snapshot};
use sr_config::Config;
use sr_core::allowance::period_key;
use sr_core::scheduler::Scheduler;
use sr_platform::Pinned;
use sr_proxy::dial::UpstreamTable;

use crate::engine::Engine;
use crate::usage;

pub const SOCKET: &str = sr_api::DEFAULT_SOCKET;
/// A client that sends nothing is let go after this long.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);
pub const USERS: &str = "/etc/smart-routing/users";

#[derive(Default)]
pub struct ProxyState {
    pub stop: Option<Arc<AtomicBool>>,
    pub listen: Option<String>,
}

pub struct Control {
    pub snapshot: Arc<Mutex<Option<Snapshot>>>,
    config_path: PathBuf,
    usage_path: PathBuf,
    proxy: Arc<Mutex<ProxyState>>,
    scheduler: Arc<Mutex<Scheduler>>,
    pinned: Arc<Pinned>,
    upstreams: UpstreamTable,
    /// Tells the service loop a setting changed, so it acts now instead of at its next timer.
    wake: Mutex<std::sync::mpsc::Sender<crate::service::Wake>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Root always may; anyone else must be listed by uid in the users file.
pub fn may_change(uid: u32, users: &Path) -> bool {
    if uid == 0 {
        return true;
    }
    fs::read_to_string(users)
        .map(|text| {
            text.lines()
                .filter_map(|l| l.trim().parse::<u32>().ok())
                .any(|listed| listed == uid)
        })
        .unwrap_or(false)
}

impl Control {
    pub fn new(engine: &Engine, wake: std::sync::mpsc::Sender<crate::service::Wake>) -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(None)),
            config_path: PathBuf::from(sr_config::SYSTEM_PATH),
            usage_path: PathBuf::from(usage::PATH),
            proxy: Arc::new(Mutex::new(ProxyState::default())),
            scheduler: Arc::clone(&engine.scheduler),
            pinned: Arc::clone(&engine.pinned),
            upstreams: Arc::clone(&engine.upstreams),
            wake: Mutex::new(wake),
        }
    }

    pub fn proxy_listen(&self) -> Option<String> {
        lock(&self.proxy).listen.clone()
    }

    /// Bind and serve; each connection gets its own thread.
    pub fn serve(self: &Arc<Self>) -> io::Result<()> {
        if let Some(dir) = Path::new(SOCKET).parent() {
            fs::create_dir_all(dir)?;
        }
        let _ = fs::remove_file(SOCKET);
        let listener = UnixListener::bind(SOCKET)?;
        fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o666))?;
        let me = Arc::clone(self);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let control = Arc::clone(&me);
                thread::spawn(move || control.handle(stream));
            }
        });
        Ok(())
    }

    fn handle(&self, mut stream: UnixStream) {
        let uid = peer_uid(&stream);
        // Any local user may connect, so a silent client or an endless line must not hold the
        // service: reads time out, and a line longer than `MAX_LINE` ends the connection.
        let _ = stream.set_read_timeout(Some(CLIENT_TIMEOUT));
        let _ = stream.set_write_timeout(Some(CLIENT_TIMEOUT));
        let Ok(copy) = stream.try_clone() else {
            return;
        };
        let mut reader = BufReader::new(copy);
        loop {
            let mut line = String::new();
            match reader
                .by_ref()
                .take(sr_api::MAX_LINE as u64)
                .read_line(&mut line)
            {
                Ok(0) => return,
                Ok(_) if !line.ends_with('\n') => return,
                Ok(_) => {}
                Err(_) => return,
            }
            let reply = match serde_json::from_str::<Request>(&line) {
                Ok(request) if request.changes_anything() => {
                    if uid.is_some_and(|u| may_change(u, Path::new(USERS))) {
                        self.respond(request)
                    } else {
                        Response::fail(
                            "Only root or a user listed in /etc/smart-routing/users can change settings.",
                        )
                    }
                }
                Ok(request) => self.respond(request),
                Err(e) => Response::fail(format!("bad request: {e}")),
            };
            let Ok(mut text) = serde_json::to_string(&reply) else {
                return;
            };
            text.push('\n');
            if stream.write_all(text.as_bytes()).is_err() {
                return;
            }
        }
    }

    fn config(&self) -> Config {
        Config::load(&self.config_path).unwrap_or_default()
    }

    fn save(&self, config: &Config) -> Response {
        match config.save(&self.config_path) {
            Ok(()) => {
                let _ = lock(&self.wake).send(crate::service::Wake::Settings);
                Response::with_config(ConfigView::redacted(config))
            }
            Err(e) => Response::fail(format!("cannot save {}: {e}", self.config_path.display())),
        }
    }

    fn respond(&self, request: Request) -> Response {
        match request {
            Request::Ping => Response::with_message("pong"),
            Request::Snapshot => {
                Response::with_snapshot(lock(&self.snapshot).clone().unwrap_or_else(|| Snapshot {
                    service: true,
                    ..Snapshot::default()
                }))
            }
            Request::GetConfig => Response::with_config(ConfigView::redacted(&self.config())),
            Request::SetConfig { config } => {
                let previous = self.config();
                let merged = config.merged(&previous);
                self.save(&merged)
            }
            Request::SetShare { link, share } => {
                let mut config = self.config();
                config.set_share(&link, share);
                self.save(&config)
            }
            Request::SetEnabled { link, enabled } => {
                let mut config = self.config();
                config.set_enabled(&link, enabled);
                self.save(&config)
            }
            Request::SetMode { mode } => {
                let mut config = self.config();
                config.mode = mode;
                self.save(&config)
            }
            Request::SetProxy { on, listen } => {
                if on {
                    let listen = listen.unwrap_or_else(|| self.config().proxy_listen);
                    self.start_proxy(&listen).map_or_else(Response::fail, |()| {
                        Response::with_message(format!("Proxy started on {listen}."))
                    })
                } else {
                    self.stop_proxy();
                    Response::with_message("Proxy stopped.")
                }
            }
            Request::ResetUsage { link } => {
                let mut data = usage::load(&self.usage_path);
                let config = self.config();
                let period = config
                    .link_for(None, &link)
                    .map_or(sr_core::allowance::Period::Month, |l| l.period);
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let key = lock(&self.snapshot)
                    .as_ref()
                    .and_then(|s| s.stats.iter().find(|l| l.name == link))
                    .and_then(|l| l.network.clone())
                    .unwrap_or(link);
                data.reset(&key, &period_key(now, period));
                if let Err(e) = usage::save(&self.usage_path, &data) {
                    return Response::fail(format!("cannot save usage: {e}"));
                }
                Response::with_message("Data usage reset.")
            }
        }
    }

    pub fn start_proxy(&self, listen: &str) -> Result<(), String> {
        let addr: SocketAddr = listen
            .parse()
            .map_err(|_| format!("{listen} is not an address like 127.0.0.1:1080"))?;
        let mut state = lock(&self.proxy);
        if state.listen.as_deref() == Some(listen) && state.stop.is_some() {
            return Ok(());
        }
        if let Some(stop) = state.stop.take() {
            stop.store(true, Ordering::Relaxed);
            if let Some(old) = state.listen.as_deref().and_then(|l| l.parse().ok()) {
                sr_proxy::server::wake(old);
            }
        }
        let listener =
            TcpListener::bind(addr).map_err(|e| format!("cannot listen on {listen}: {e}"))?;
        let proxy = Arc::new(sr_proxy::server::Proxy::new(
            Arc::clone(&self.scheduler),
            Arc::new(sr_proxy::dial::PlatformDialer::new(
                Arc::clone(&self.pinned),
                Arc::clone(&self.upstreams),
            )),
            Duration::from_secs(8),
        ));
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        thread::spawn(move || proxy.serve_until(listener, &flag));
        state.stop = Some(stop);
        state.listen = Some(listen.to_owned());
        Ok(())
    }

    pub fn stop_proxy(&self) {
        let mut state = lock(&self.proxy);
        if let Some(stop) = state.stop.take() {
            stop.store(true, Ordering::Relaxed);
            if let Some(addr) = state.listen.as_deref().and_then(|l| l.parse().ok()) {
                sr_proxy::server::wake(addr);
            }
        }
        state.listen = None;
    }
}

fn peer_uid(stream: &UnixStream) -> Option<u32> {
    rustix::net::sockopt::socket_peercred(stream)
        .ok()
        .map(|cred| cred.uid.as_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_may_always_change_and_listed_users_may_too() {
        let dir = std::env::temp_dir().join(format!("sr-users-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("users");
        fs::write(&path, "1000\n1001\n").unwrap();
        assert!(may_change(0, &path));
        assert!(may_change(1000, &path));
        assert!(!may_change(1002, &path));
        assert!(!may_change(1000, &dir.join("missing")));
        fs::remove_dir_all(dir).ok();
    }
}
