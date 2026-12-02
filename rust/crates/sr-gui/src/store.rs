//! The editable config. With the service running, both reading and saving go through its control
//! socket so the window and the routes never disagree. Without it, the user's own file is used.

use std::path::PathBuf;

use sr_api::{Client, ConfigView, Request};
use sr_config::Config;

pub struct Store {
    pub config: Config,
    demo: bool,
    client: Option<Client>,
    /// Proxy names whose passwords only the service knows.
    passwords: Vec<String>,
    path: PathBuf,
    /// Result of the last load or save, shown next to the Save button.
    pub message: Option<Result<String, String>>,
}

impl Store {
    pub fn load() -> Self {
        if let Some(client) = Client::connect_default() {
            if let Ok(reply) = client.call(&Request::GetConfig) {
                if let Some(view) = reply.config {
                    return Self {
                        config: view.config,
                        demo: false,
                        client: Some(client),
                        passwords: view.passwords,
                        path: PathBuf::from(sr_api::DEFAULT_SOCKET),
                        message: None,
                    };
                }
            }
        }
        let (config, message) = match Config::load(&sr_config::default_path()) {
            Ok(c) => (c, None),
            Err(e) => (
                Config::default(),
                Some(Err(format!("{e}; showing defaults"))),
            ),
        };
        Self {
            config,
            demo: false,
            client: None,
            passwords: Vec::new(),
            path: sr_config::save_path(),
            message,
        }
    }

    /// In-memory settings for `--demo`: nothing is read from or written to the real config.
    pub fn demo() -> Self {
        let mut config = Config {
            proxy_autostart: false,
            setup_done: true,
            mode: sr_config::SharingMode::Vpn,
            ..Config::default()
        };
        config.links.insert(
            "wlan0".into(),
            sr_config::LinkConfig {
                name: Some("Home Wi-Fi".into()),
                color: Some("teal".into()),
                share: 3,
                limit_mbit: 120.0,
                allowance_gb: 20.0,
                period: sr_core::allowance::Period::Week,
                ..Default::default()
            },
        );
        config.links.insert(
            "eno1".into(),
            sr_config::LinkConfig {
                name: Some("Office cable".into()),
                color: Some("steel".into()),
                share: 2,
                ..Default::default()
            },
        );
        config.links.insert(
            "enp5s0f3u1i1".into(),
            sr_config::LinkConfig {
                name: Some("Pixel 8".into()),
                color: Some("amber".into()),
                share: 1,
                ..Default::default()
            },
        );
        config.proxies.push(sr_config::ProxyConfig {
            name: "Pixel 8 proxy".into(),
            kind: sr_config::ProxyKind::Socks5,
            networks: vec!["usb:demo".into()],
            port: 1080,
            addr: None,
            user: None,
            pass: None,
            via: None,
        });
        config.apps.push(sr_config::AppRule {
            id: "org.mozilla.firefox".into(),
            exe: Some("firefox".into()),
            connections: vec!["Home Wi-Fi".into()],
            backup: Some("Pixel 8".into()),
            limit_mbit: 100.0,
        });
        Self {
            config,
            demo: true,
            client: None,
            passwords: Vec::new(),
            path: std::path::PathBuf::new(),
            message: None,
        }
    }

    pub fn save(&mut self) {
        if self.demo {
            self.message = Some(Ok("Demo mode: settings are not saved.".into()));
            return;
        }
        if let Some(client) = &self.client {
            let view = ConfigView {
                config: self.config.clone(),
                passwords: self.passwords.clone(),
            };
            self.message = Some(match client.call(&Request::SetConfig { config: view }) {
                Ok(reply) if reply.ok => {
                    if let Some(saved) = reply.config {
                        self.config = saved.config;
                        self.passwords = saved.passwords;
                    }
                    Ok("Saved. The background service applies it.".into())
                }
                Ok(reply) => Err(reply
                    .error
                    .unwrap_or_else(|| "The service refused the settings.".into())),
                Err(e) => Err(format!("Could not reach the background service: {e}")),
            });
            return;
        }
        self.path = sr_config::save_path();
        self.message = Some(match self.config.save(&self.path) {
            Ok(()) => Ok(format!("Saved to {}", self.path.display())),
            Err(e) => Err(format!("Could not save {}: {e}", self.path.display())),
        });
    }

    /// Make sure every connection the app currently sees has an entry to edit.
    pub fn ensure_links<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) {
        for n in names {
            self.config.links.entry(n.to_owned()).or_default();
        }
    }
}
