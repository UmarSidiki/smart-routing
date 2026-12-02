//! One TOML file for every setting. Missing keys take defaults, so a partial file is valid.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sr_core::allowance::Period;
use sr_core::scheduler::{Settings, V6Mode};

pub const SYSTEM_PATH: &str = "/etc/smart-routing/config.toml";

/// The eight named colours a connection can choose from; the window maps each to a light and a
/// dark value. Kinds have defaults: Wi-Fi teal, phone amber, wired steel.
pub const COLORS: [&str; 8] = [
    "teal", "amber", "steel", "violet", "rose", "lime", "sky", "slate",
];

/// How apps reach the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SharingMode {
    Off,
    Route,
    Vpn,
}

impl Default for SharingMode {
    /// A config written before modes existed starts in VPN mode on Linux, where the adapter is
    /// available; elsewhere the local proxy and route mode behave as before.
    fn default() -> Self {
        if cfg!(target_os = "linux") {
            Self::Vpn
        } else {
            Self::Route
        }
    }
}

impl SharingMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Route => "Route mode",
            Self::Vpn => "VPN mode",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ipv6 {
    #[default]
    Auto,
    On,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyKind {
    #[default]
    Socks5,
    Http,
}

impl ProxyKind {
    /// The name people know, for screens and the command line.
    pub fn label(self) -> &'static str {
        match self {
            Self::Socks5 => "SOCKS5",
            Self::Http => "HTTP",
        }
    }
}

pub const DEFAULT_PROXY_PORT: u16 = 1080;

/// An upstream proxy (usually a phone sharing its data) that is used as one more link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub name: String,
    #[serde(default)]
    pub kind: ProxyKind,
    /// Networks you trust to have the phone's proxy at their gateway. The address is looked up
    /// each round, because a hotspot's subnet changes.
    #[serde(default)]
    pub networks: Vec<String>,
    #[serde(default = "default_proxy_port")]
    pub port: u16,
    /// A fixed address; older files have only this. Without it the gateway of `networks` is used.
    #[serde(default)]
    pub addr: Option<std::net::SocketAddr>,
    pub user: Option<String>,
    pub pass: Option<String>,
    /// The adapter this proxy is reached over, filled in each round. Never written to the file.
    #[serde(skip)]
    pub via: Option<String>,
}

fn default_proxy_port() -> u16 {
    DEFAULT_PROXY_PORT
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkConfig {
    /// Takes part in sharing. Off keeps the connection out without forgetting its share.
    pub enabled: bool,
    /// Relative traffic share, used when automatic weights are off. 0 also means off (older files).
    pub share: u32,
    /// Speed cap in Mbit/s for each direction; 0 means unlimited.
    pub limit_mbit: f64,
    /// Your own name for the connection; shown instead of the adapter name.
    pub name: Option<String>,
    /// One of [`COLORS`]; `None` means the kind's default.
    pub color: Option<String>,
    /// Data allowance in GB per period; 0 means none.
    pub allowance_gb: f64,
    pub period: Period,
}

impl Default for LinkConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            share: 1,
            limit_mbit: 0.0,
            name: None,
            color: None,
            allowance_gb: 0.0,
            period: Period::Month,
        }
    }
}

impl LinkConfig {
    /// Whether the connection takes part at all.
    pub fn in_use(&self) -> bool {
        self.enabled && self.share > 0
    }
}

/// Which connections one app may use, with an optional backup and speed cap.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppRule {
    /// The app id: its desktop file id (what its systemd scope carries), or a program name.
    pub id: String,
    /// The program's file name, so the rule also finds the app when it was started from a
    /// terminal (where it runs in the terminal's scope).
    pub exe: Option<String>,
    /// Connection keys (networks or adapters); empty means every connection.
    pub connections: Vec<String>,
    pub backup: Option<String>,
    /// Speed cap for this app in Mbit/s; 0 means none.
    pub limit_mbit: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// Follow the desktop's light or dark setting.
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Weight links by measured speed instead of the configured shares.
    pub auto_weights: bool,
    pub ipv6: Ipv6,
    /// Keep game traffic (UDP) on one link so the source address stays stable.
    pub game_mode: bool,
    pub phone_cooling: bool,
    pub cool_mbit: f64,
    pub proxy_listen: String,
    /// Start the local proxy when the app opens.
    pub proxy_autostart: bool,
    /// How apps reach the engine: off, kernel routes or the local VPN adapter.
    pub mode: SharingMode,
    pub links: BTreeMap<String, LinkConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub proxies: Vec<ProxyConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<AppRule>,
    /// The first-run welcome has been dismissed.
    pub setup_done: bool,
    /// Desktop notifications when a connection drops, returns or cools down.
    pub notifications: bool,
    pub appearance: Appearance,
}

impl Default for Config {
    fn default() -> Self {
        let s = Settings::default();
        Self {
            auto_weights: s.auto,
            ipv6: Ipv6::Auto,
            game_mode: s.game_mode,
            phone_cooling: s.phone_cooling,
            cool_mbit: s.cool_mbit,
            proxy_listen: "127.0.0.1:1080".into(),
            proxy_autostart: true,
            mode: SharingMode::default(),
            links: BTreeMap::new(),
            proxies: Vec::new(),
            apps: Vec::new(),
            setup_done: false,
            notifications: true,
            appearance: Appearance::Auto,
        }
    }
}

#[derive(Debug)]
pub enum ConfigError {
    Io(io::Error),
    Parse(toml::de::Error),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Parse(e) => write!(f, "invalid config: {e}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        toml::from_str(text).map_err(ConfigError::Parse)
    }

    /// Read a file; a missing file is the default config, a broken one is an error.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        match fs::read_to_string(path) {
            Ok(t) => Self::parse(&t),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(ConfigError::Io(e)),
        }
    }

    /// Write atomically so a crash never leaves a half-written file for the daemon to read.
    /// The file is private: it can hold proxy passwords.
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let text =
            toml::to_string_pretty(self).map_err(|e| ConfigError::Io(io::Error::other(e)))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(ConfigError::Io)?;
        }
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, text).map_err(ConfigError::Io)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))
                .map_err(ConfigError::Io)?;
        }
        fs::rename(&tmp, path).map_err(ConfigError::Io)
    }

    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    pub fn set_share(&mut self, link: &str, share: u32) {
        self.links.entry(link.to_owned()).or_default().share = share;
    }

    /// A connection's settings: the network key first, then the adapter name (older files).
    pub fn link_for<'a>(&'a self, key: Option<&str>, adapter: &str) -> Option<&'a LinkConfig> {
        key.and_then(|k| self.links.get(k))
            .or_else(|| self.links.get(adapter))
    }

    pub fn share_for(&self, key: Option<&str>, adapter: &str) -> u32 {
        self.link_for(key, adapter)
            .map_or(1, |l| if l.in_use() { l.share.max(1) } else { 0 })
    }

    pub fn cap_for(&self, key: Option<&str>, adapter: &str) -> f64 {
        self.link_for(key, adapter).map_or(0.0, |l| l.limit_mbit)
    }

    pub fn enabled_for(&self, key: Option<&str>, adapter: &str) -> bool {
        self.link_for(key, adapter).is_none_or(LinkConfig::in_use)
    }

    pub fn app_rule(&self, id: &str) -> Option<&AppRule> {
        self.apps.iter().find(|r| r.id == id)
    }

    /// Switch a connection on or off. Switching on a connection whose share was 0 (the older way
    /// to say "off") gives it share 1, so it really comes back.
    pub fn set_enabled(&mut self, link: &str, on: bool) {
        let l = self.links.entry(link.to_owned()).or_default();
        l.enabled = on;
        if on && l.share == 0 {
            l.share = 1;
        }
    }

    pub fn settings(&self) -> Settings {
        Settings {
            auto: self.auto_weights,
            game_mode: self.game_mode,
            phone_cooling: self.phone_cooling,
            cool_mbit: self.cool_mbit,
            v6: match self.ipv6 {
                Ipv6::Auto => V6Mode::Auto,
                Ipv6::On => V6Mode::On,
                Ipv6::Off => V6Mode::Off,
            },
        }
    }

    /// Share per connection; 0 for a connection that is switched off.
    pub fn shares(&self) -> HashMap<String, u32> {
        self.links
            .iter()
            .map(|(n, l)| (n.clone(), if l.in_use() { l.share } else { 0 }))
            .collect()
    }

    /// Caps for `Limits` in Mbit/s, only where one is set.
    pub fn caps(&self) -> HashMap<String, f64> {
        self.links
            .iter()
            .filter(|(_, l)| l.limit_mbit > 0.0)
            .map(|(n, l)| (n.clone(), l.limit_mbit))
            .collect()
    }
}

fn user_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .map(|d| d.join("smart-routing/config.toml"))
}

/// `$XDG_CONFIG_HOME/smart-routing/config.toml` for users, falling back to the system file.
pub fn default_path() -> PathBuf {
    match user_path() {
        Some(p) if p.exists() => p,
        _ => PathBuf::from(SYSTEM_PATH),
    }
}

/// Where a program without admin rights should write: the file `default_path` reads if it can
/// be changed, otherwise the user's own file (which then takes over, because it is read first).
pub fn save_path() -> PathBuf {
    let current = default_path();
    let writable = fs::OpenOptions::new().append(true).open(&current).is_ok();
    match user_path() {
        Some(user) if !writable => user,
        _ => current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_is_all_defaults() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
    }

    #[test]
    fn partial_file_keeps_defaults_for_the_rest() {
        let c =
            Config::parse("ipv6 = \"off\"\n[links.wlan0]\nshare = 3\nlimit_mbit = 50.0\n").unwrap();
        assert_eq!(c.ipv6, Ipv6::Off);
        assert_eq!(c.proxy_listen, "127.0.0.1:1080");
        assert_eq!(
            c.links["wlan0"],
            LinkConfig {
                enabled: true,
                share: 3,
                limit_mbit: 50.0,
                ..LinkConfig::default()
            }
        );
        assert_eq!(c.settings().v6, V6Mode::Off);
    }

    #[test]
    fn parses_phone_proxies() {
        let c = Config::parse(
            "[[proxies]]\nname = \"phone\"\naddr = \"192.168.42.129:1080\"\n[[proxies]]\nname = \"p2\"\nkind = \"http\"\naddr = \"10.0.0.2:8080\"\nuser = \"u\"\npass = \"p\"\n",
        )
        .unwrap();
        assert_eq!(c.proxies.len(), 2);
        assert_eq!(c.proxies[0].kind, ProxyKind::Socks5);
        assert_eq!(c.proxies[1].kind, ProxyKind::Http);
        assert_eq!(c.proxies[1].user.as_deref(), Some("u"));
        assert!(Config::parse("[[proxies]]\nname = \"x\"\naddr = \"not-an-address\"\n").is_err());
    }

    #[test]
    fn shares_and_caps_are_extracted() {
        let c = Config::parse("[links.a]\nshare = 2\nlimit_mbit = 10.0\n[links.b]\nshare = 0\n")
            .unwrap();
        assert_eq!(c.shares()["a"], 2);
        assert_eq!(c.shares()["b"], 0);
        let caps = c.caps();
        assert_eq!(caps.get("a"), Some(&10.0));
        assert!(!caps.contains_key("b"));
    }

    #[test]
    fn a_connection_switched_off_reports_share_zero_and_comes_back_on() {
        let mut c =
            Config::parse("[links.a]\nenabled = false\nshare = 3\n[links.b]\nshare = 0\n").unwrap();
        assert_eq!(c.shares()["a"], 0);
        assert_eq!(c.shares()["b"], 0);
        c.set_enabled("a", true);
        c.set_enabled("b", true);
        assert_eq!(c.shares()["a"], 3, "the old share is kept");
        assert_eq!(c.shares()["b"], 1, "an old share-0 off comes back at 1");
    }

    #[test]
    fn bad_input_is_an_error_and_missing_file_is_default() {
        assert!(Config::parse("ipv6 = \"sometimes\"").is_err());
        assert!(Config::parse("share = [").is_err());
        assert_eq!(
            Config::load(Path::new("/nonexistent/sr.toml")).unwrap(),
            Config::default()
        );
    }

    #[test]
    fn save_then_load_roundtrips() {
        let dir = std::env::temp_dir().join(format!("sr-config-{}", std::process::id()));
        let path = dir.join("config.toml");
        let mut c = Config::default();
        c.set_share("eth0", 4);
        c.game_mode = true;
        c.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), c);
        fs::remove_dir_all(dir).unwrap();
    }
}
