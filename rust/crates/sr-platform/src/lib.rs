//! The OS-specific edge. Linux can bond with kernel routes (`can_route`); macOS and Windows have no
//! weighted multipath routes, so there the SOCKS proxy does the bonding and only needs the
//! link list, counters and pinned dialing. Parsers compile everywhere so they are tested on Linux.

pub mod dial;
pub mod macos;
pub mod windows;

#[cfg(target_os = "linux")]
pub mod apply;
#[cfg(target_os = "linux")]
pub mod counters;
#[cfg(target_os = "linux")]
mod linux;
mod pinned;

use std::sync::Arc;

use sr_linux::model::{Interface, RoutePlan};

pub use pinned::Pinned;

pub trait Platform: Send + Sync {
    fn name(&self) -> &'static str;
    fn interfaces(&self) -> Result<Vec<Interface>, String>;
    /// Cumulative (received, sent) bytes for a link.
    fn counters(&self, link: &str) -> Option<(u64, u64)>;
    /// OS interface index, needed to pin sockets on macOS and Linux.
    fn interface_index(&self, link: &str) -> Option<u32>;
    /// True where the OS can load-balance with routes; otherwise use the proxy.
    fn can_route(&self) -> bool;
    fn apply(&self, plan: &RoutePlan) -> Result<(), String>;
}

/// Run a program and return stdout, or its error text.
#[cfg(not(target_os = "linux"))]
pub(crate) fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) const NO_ROUTES: &str = "this OS has no weighted multipath routes; use `sr proxy`";

#[cfg(target_os = "linux")]
pub fn host() -> Arc<dyn Platform> {
    Arc::new(linux::Linux)
}

#[cfg(target_os = "macos")]
pub fn host() -> Arc<dyn Platform> {
    Arc::new(macos::Mac)
}

#[cfg(target_os = "windows")]
pub fn host() -> Arc<dyn Platform> {
    Arc::new(windows::Windows)
}

/// True when running with administrator rights (root on Unix). Always false on Windows, where
/// nothing here needs it: only the Linux route path does.
pub fn is_root() -> bool {
    #[cfg(unix)]
    {
        rustix::process::geteuid().is_root()
    }
    #[cfg(not(unix))]
    {
        false
    }
}
