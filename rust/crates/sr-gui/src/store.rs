//! The editable config. With the service running, both reading and saving go through its control
//! socket so the window and the routes never disagree. Without it, the user's own file is used.

use std::path::PathBuf;

use sr_api::{Client, ConfigView, Request};
use sr_config::Config;

pub struct Store {
    pub config: Config,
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
            client: None,
            passwords: Vec::new(),
            path: sr_config::save_path(),
            message,
        }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    pub fn save(&mut self) {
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
