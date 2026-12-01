//! The editable config file. The engine re-reads it every round, so saving is enough.

use std::path::PathBuf;

use sr_config::Config;

pub struct Store {
    pub config: Config,
    path: PathBuf,
    /// Result of the last load or save, shown next to the Save button.
    pub message: Option<Result<String, String>>,
}

impl Store {
    pub fn load() -> Self {
        let (config, message) = match Config::load(&sr_config::default_path()) {
            Ok(c) => (c, None),
            Err(e) => (
                Config::default(),
                Some(Err(format!("{e}; showing defaults"))),
            ),
        };
        Self {
            config,
            path: sr_config::save_path(),
            message,
        }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    pub fn save(&mut self) {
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
