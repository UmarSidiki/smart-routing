//! Kernel settings route mode needs: per-flow multipath hashing so every connection to one
//! server can use a different link, and loose reverse-path filtering so replies to pinned
//! sockets are not dropped. The first values are saved so stopping can put them back.

use std::fs;
use std::io;
use std::path::Path;

pub const HASH_V4: &str = "net/ipv4/fib_multipath_hash_policy";
pub const HASH_V6: &str = "net/ipv6/fib_multipath_hash_policy";
/// Where the kernel settings live on a real system.
pub const SYSTEM_ROOT: &str = "/proc/sys";
/// Where the previous values are kept so stopping can put them back.
pub const BACKUP: &str = "/run/smart-routing/sysctl.bak";

fn read_value(root: &Path, key: &str) -> Option<String> {
    fs::read_to_string(root.join(key))
        .ok()
        .map(|v| v.trim().to_owned())
}

fn write_value(root: &Path, key: &str, value: &str) -> io::Result<()> {
    let path = root.join(key);
    if !path.exists() {
        // A proxy has no kernel interface and so no rp_filter; nothing to set.
        return Ok(());
    }
    fs::write(path, format!("{value}\n"))
}

/// The keys and values route mode sets, in a stable order.
pub fn desired(links: &[String]) -> Vec<(String, String)> {
    let mut out = vec![
        (HASH_V4.to_owned(), "1".to_owned()),
        (HASH_V6.to_owned(), "1".to_owned()),
    ];
    for link in links {
        out.push((format!("net/ipv4/conf/{link}/rp_filter"), "2".to_owned()));
    }
    out
}

fn saved_values(backup: &Path) -> Vec<(String, String)> {
    fs::read_to_string(backup)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(' ')?;
            Some((k.to_owned(), v.trim().to_owned()))
        })
        .collect()
}

fn save_originals(root: &Path, backup: &Path, keys: &[(String, String)]) -> Result<(), String> {
    let path = backup;
    let mut saved = saved_values(backup);
    let mut changed = false;
    for (key, _) in keys {
        if saved.iter().any(|(k, _)| k == key) {
            continue;
        }
        let Some(value) = read_value(root, key) else {
            continue;
        };
        saved.push((key.clone(), value));
        changed = true;
    }
    if !changed && path.exists() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let text: String = saved.iter().map(|(k, v)| format!("{k} {v}\n")).collect();
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Set what route mode needs; the first call remembers the values to restore later.
pub fn apply(root: &Path, backup: &Path, links: &[String]) -> Result<(), String> {
    let keys = desired(links);
    save_originals(root, backup, &keys)?;
    for (key, value) in &keys {
        write_value(root, key, value).map_err(|e| format!("{key}: {e}"))?;
    }
    Ok(())
}

/// Put back the values found before the first [`apply`]; returns how many were restored.
pub fn restore(root: &Path, backup: &Path) -> Result<usize, String> {
    let saved = saved_values(backup);
    for (key, value) in &saved {
        write_value(root, key, value).map_err(|e| format!("{key}: {e}"))?;
    }
    match fs::remove_file(backup) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    Ok(saved.len())
}

/// Both hash policies, for the Health page.
pub fn hash_policies(root: &Path) -> (Option<String>, Option<String>) {
    (read_value(root, HASH_V4), read_value(root, HASH_V6))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sr-sysctl-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("net/ipv4/conf/wlan0")).unwrap();
        fs::create_dir_all(d.join("net/ipv6")).unwrap();
        fs::write(d.join(HASH_V4), "0\n").unwrap();
        fs::write(d.join(HASH_V6), "0\n").unwrap();
        fs::write(d.join("net/ipv4/conf/wlan0/rp_filter"), "1\n").unwrap();
        d
    }

    #[test]
    fn sets_hashing_and_loose_filtering_then_restores_originals() {
        let root = temp("roundtrip");
        let backup = root.join("sysctl.bak");
        apply(&root, &backup, &["wlan0".into(), "proxy0".into()]).unwrap();
        assert_eq!(read_value(&root, HASH_V4).as_deref(), Some("1"));
        assert_eq!(read_value(&root, HASH_V6).as_deref(), Some("1"));
        let rp = read_value(&root, "net/ipv4/conf/wlan0/rp_filter");
        assert_eq!(rp.as_deref(), Some("2"));
        assert!(!root.join("net/ipv4/conf/proxy0").exists(), "skipped");

        assert_eq!(restore(&root, &backup).unwrap(), 3);
        assert_eq!(read_value(&root, HASH_V4).as_deref(), Some("0"));
        assert_eq!(read_value(&root, HASH_V6).as_deref(), Some("0"));
        let rp = read_value(&root, "net/ipv4/conf/wlan0/rp_filter");
        assert_eq!(rp.as_deref(), Some("1"));
        assert!(!backup.exists());
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_second_apply_keeps_the_first_originals() {
        let root = temp("twice");
        let backup = root.join("sysctl.bak");
        apply(&root, &backup, &["wlan0".into()]).unwrap();
        apply(&root, &backup, &["wlan0".into(), "eth0".into()]).unwrap();
        restore(&root, &backup).unwrap();
        assert_eq!(read_value(&root, HASH_V4).as_deref(), Some("0"));
        assert_eq!(
            read_value(&root, "net/ipv4/conf/wlan0/rp_filter").as_deref(),
            Some("1")
        );
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn restore_without_a_backup_is_fine() {
        let root = temp("empty");
        let backup = root.join("sysctl.bak");
        assert_eq!(restore(&root, &backup).unwrap(), 0);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn health_reads_both_policies() {
        let root = temp("health");
        assert_eq!(hash_policies(&root), (Some("0".into()), Some("0".into())));
        fs::remove_dir_all(root).ok();
    }
}
