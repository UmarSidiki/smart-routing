//! Where data allowances are kept: `/var/lib/smart-routing/usage.json`, written every few
//! seconds so a crash loses at most a few seconds of counting.

use std::fs;
use std::io;
use std::path::Path;

use sr_core::allowance::Usage;

pub const PATH: &str = "/var/lib/smart-routing/usage.json";

pub fn load(path: &Path) -> Usage {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, usage: &Usage) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(usage).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_survives_a_save_and_load() {
        let dir = std::env::temp_dir().join(format!("sr-usage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("usage.json");
        let mut u = Usage::default();
        u.add("Home-5G", "2026-12", 1234);
        save(&path, &u).unwrap();
        assert_eq!(load(&path), u);
        assert_eq!(load(&dir.join("missing.json")), Usage::default());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        fs::remove_dir_all(dir).ok();
    }
}
