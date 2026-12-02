//! An earlier version installed NetworkManager scripts that rewrite the default route. They fight
//! the service, so they are detected and moved aside (never deleted).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const DISPATCHER: &str = "etc/NetworkManager/dispatcher.d";
const BIN_DIR: &str = "usr/local/bin";
const OLD_LIB: &str = "usr/lib/smart-routing";
/// Files from the earlier implementation that still change routes or start tunnels.
const DISPATCHER_PREFIXES: [&str; 2] = ["90-smart-multipath", "99-tun2socks"];
const BIN_NAMES: [&str; 3] = [
    "smart-multipath.sh",
    "smart-routing",
    "smart-routing-python",
];

fn old_in_dispatcher(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(root.join(DISPATCHER)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            DISPATCHER_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix))
        })
        .collect()
}

/// Old files and the old Python app directory still in place under `root`.
pub fn find(root: &Path) -> Vec<PathBuf> {
    let mut out = old_in_dispatcher(root);
    out.extend(
        BIN_NAMES
            .iter()
            .map(|n| root.join(BIN_DIR).join(n))
            .filter(|p| p.exists()),
    );
    let old_lib = root.join(OLD_LIB);
    if old_lib.exists() {
        out.push(old_lib);
    }
    out
}

fn unique(dest: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = dest.join(name);
    if !first.exists() {
        return first;
    }
    let mut n = 2;
    loop {
        let candidate = dest.join(format!("{}.{n}", name.to_string_lossy()));
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

fn move_aside(from: &Path, dest: &Path) -> io::Result<()> {
    let name = from.file_name().unwrap_or_default();
    let to = unique(dest, name);
    if fs::rename(from, &to).is_ok() {
        return Ok(());
    }
    if from.is_dir() {
        copy_dir(from, &to)?;
        fs::remove_dir_all(from)
    } else {
        fs::copy(from, &to)?;
        fs::remove_file(from)
    }
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)?.flatten() {
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

/// Move them to `etc/smart-routing/legacy/`. Returns what was moved.
pub fn disable(root: &Path) -> io::Result<Vec<PathBuf>> {
    let dest = root.join("etc/smart-routing/legacy");
    let found = find(root);
    if found.is_empty() {
        return Ok(found);
    }
    fs::create_dir_all(&dest)?;
    for f in &found {
        move_aside(f, &dest)?;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_scripts_are_found_and_moved_aside() {
        let root = std::env::temp_dir().join(format!("sr-legacy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join(DISPATCHER);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("90-smart-multipath"), "x").unwrap();
        fs::write(dir.join("99-tun2socks"), "x").unwrap();
        fs::write(dir.join("unrelated"), "x").unwrap();
        let bin = root.join(BIN_DIR);
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("smart-multipath.sh"), "x").unwrap();
        fs::create_dir_all(root.join(OLD_LIB)).unwrap();
        assert_eq!(find(&root).len(), 4);
        assert_eq!(disable(&root).unwrap().len(), 4);
        assert!(find(&root).is_empty());
        assert!(dir.join("unrelated").exists());
        assert!(root
            .join("etc/smart-routing/legacy/90-smart-multipath")
            .exists());
        assert!(root.join("etc/smart-routing/legacy/99-tun2socks").exists());
        assert!(root
            .join("etc/smart-routing/legacy/smart-multipath.sh")
            .exists());
        assert!(root.join("etc/smart-routing/legacy/smart-routing").exists());
        assert!(disable(&root).unwrap().is_empty());
    }
}
