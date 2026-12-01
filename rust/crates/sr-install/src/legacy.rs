//! The Python version installed NetworkManager scripts that rewrite the default route. They fight
//! the Rust service, so they are detected and moved aside (never deleted).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const DISPATCHER: &str = "etc/NetworkManager/dispatcher.d";
const NAMES: [&str; 2] = ["90-smart-multipath", "smart-multipath.sh"];

/// Old scripts still in place under `root`.
pub fn find(root: &Path) -> Vec<PathBuf> {
    NAMES
        .iter()
        .map(|n| root.join(DISPATCHER).join(n))
        .filter(|p| p.is_file())
        .collect()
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
        let name = f.file_name().unwrap_or_default();
        // rename fails across filesystems; copy then remove covers that.
        let to = dest.join(name);
        fs::copy(f, &to)?;
        fs::remove_file(f)?;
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
        fs::write(dir.join("unrelated"), "x").unwrap();
        assert_eq!(find(&root).len(), 1);
        assert_eq!(disable(&root).unwrap().len(), 1);
        assert!(find(&root).is_empty());
        assert!(dir.join("unrelated").exists());
        assert!(root
            .join("etc/smart-routing/legacy/90-smart-multipath")
            .exists());
        assert!(disable(&root).unwrap().is_empty());
    }
}
