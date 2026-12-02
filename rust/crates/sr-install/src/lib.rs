//! Everything is written under a `root` directory (`/` in real use) so it is tested in a temp dir.

pub mod distro;
pub mod files;
pub mod legacy;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const SERVICE: &str = "smart-routing.service";
const BINARIES: [&str; 2] = ["sr", "smart-routing-gui"];

/// Paths of everything the installer owns, relative to `root`.
pub struct Layout {
    pub bin_dir: PathBuf,
    pub unit: PathBuf,
    pub config: PathBuf,
    /// Users besides root who may change settings through the control socket.
    pub users: PathBuf,
    pub desktop: PathBuf,
    /// The app's logo, found by the desktop entry's `Icon=smart-routing`.
    pub icon: PathBuf,
}

impl Layout {
    pub fn new(root: &Path) -> Self {
        Self {
            bin_dir: root.join("usr/local/bin"),
            unit: root.join("etc/systemd/system").join(SERVICE),
            config: root.join("etc/smart-routing/config.toml"),
            users: root.join("etc/smart-routing/users"),
            desktop: root.join("usr/share/applications/smart-routing.desktop"),
            icon: root.join("usr/share/icons/hicolor/scalable/apps/smart-routing.svg"),
        }
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_: &Path, _: u32) -> io::Result<()> {
    Ok(())
}

fn write(path: &Path, text: &str, mode: u32) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, text)?;
    set_mode(path, mode)
}

/// Where distro packages (.deb, .rpm, Arch) put the unit; `sr install` uses `/etc` instead.
pub const PACKAGED_UNIT: &str = "usr/lib/systemd/system";

/// True when the background service is installed under `root`, by `sr install` or a package.
pub fn service_installed(root: &Path) -> bool {
    Layout::new(root).unit.exists() || root.join(PACKAGED_UNIT).join(SERVICE).exists()
}

/// Copy the binaries found in `from`, write the unit, desktop entry and (never overwriting) config.
/// The GUI binary is optional so a headless build still installs. `user` is the person who ran
/// `sr install`; they may change settings without root through the control socket. When the
/// system config does not exist yet and `user_config` does, that file is moved into place so the
/// service starts with the settings the window already had.
pub fn install(
    root: &Path,
    from: &Path,
    user: Option<u32>,
    user_config: Option<&Path>,
) -> io::Result<Layout> {
    let layout = Layout::new(root);
    fs::create_dir_all(&layout.bin_dir)?;
    for name in BINARIES {
        let src = from.join(name);
        if !src.exists() {
            if name == "sr" {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{} not found", src.display()),
                ));
            }
            continue;
        }
        let dest = layout.bin_dir.join(name);
        // Replace by rename, so a running daemon never makes the copy fail with ETXTBSY.
        let tmp = dest.with_extension("new");
        fs::copy(&src, &tmp)?;
        set_mode(&tmp, 0o755)?;
        fs::rename(&tmp, &dest)?;
    }
    let bin = Path::new("/usr/local/bin");
    write(&layout.unit, &files::systemd_unit(bin), 0o644)?;
    write(&layout.desktop, &files::desktop_entry(bin), 0o644)?;
    write(&layout.icon, files::ICON_SVG, 0o644)?;
    if !layout.config.exists() {
        let text = match user_config.filter(|p| p.is_file()) {
            Some(path) => fs::read_to_string(path)?,
            None => sr_config::Config::default()
                .to_toml()
                .map_err(io::Error::other)?,
        };
        write(&layout.config, &text, 0o600)?;
    }
    if let Some(uid) = user.filter(|u| *u != 0) {
        write(&layout.users, &format!("{uid}\n"), 0o644)?;
    }
    Ok(layout)
}

/// Remove what `install` placed. Config is kept so settings survive a reinstall.
pub fn uninstall(root: &Path) -> io::Result<Vec<PathBuf>> {
    let layout = Layout::new(root);
    let mut files: Vec<PathBuf> = BINARIES.iter().map(|b| layout.bin_dir.join(b)).collect();
    files.extend([layout.unit, layout.desktop, layout.icon, layout.users]);
    let mut removed = Vec::new();
    for f in files {
        match fs::remove_file(&f) {
            Ok(()) => removed.push(f),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sr-install-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn install_places_files_and_keeps_existing_config() {
        let (root, from) = (temp("root"), temp("from"));
        fs::write(from.join("sr"), "bin").unwrap();
        let layout = install(&root, &from, None, None).unwrap();
        assert!(layout.bin_dir.join("sr").exists());
        assert!(!layout.bin_dir.join("smart-routing-gui").exists());
        let unit = fs::read_to_string(&layout.unit).unwrap();
        assert!(unit.contains("ExecStart=/usr/local/bin/sr daemon"));
        assert!(unit.contains("ExecStopPost=/usr/local/bin/sr cleanup"));
        fs::write(&layout.config, "ipv6 = \"off\"\n").unwrap();
        install(&root, &from, None, None).unwrap();
        assert_eq!(
            fs::read_to_string(&layout.config).unwrap(),
            "ipv6 = \"off\"\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(layout.bin_dir.join("sr"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[test]
    fn first_install_takes_the_users_own_settings() {
        let (root, from) = (temp("root-mig"), temp("from-mig"));
        fs::write(from.join("sr"), "bin").unwrap();
        let user_config = from.join("user-config.toml");
        fs::write(&user_config, "ipv6 = \"off\"\n").unwrap();
        let layout = install(&root, &from, Some(1000), Some(&user_config)).unwrap();
        assert_eq!(
            fs::read_to_string(&layout.config).unwrap(),
            "ipv6 = \"off\"\n"
        );
        fs::remove_dir_all(root).ok();
        fs::remove_dir_all(from).ok();
    }

    #[test]
    fn install_without_the_cli_binary_fails() {
        let (root, from) = (temp("root2"), temp("from2"));
        assert_eq!(
            install(&root, &from, None, None).err().unwrap().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn uninstall_removes_files_but_not_config() {
        let (root, from) = (temp("root3"), temp("from3"));
        fs::write(from.join("sr"), "bin").unwrap();
        let layout = install(&root, &from, None, None).unwrap();
        let removed = uninstall(&root).unwrap();
        assert_eq!(
            removed.len(),
            4,
            "sr, the unit, the desktop entry and the logo"
        );
        assert!(layout.config.exists() && !layout.unit.exists() && !layout.icon.exists());
        assert!(uninstall(&root).unwrap().is_empty());
    }

    #[test]
    fn install_records_the_user_who_may_change_settings() {
        let (root, from) = (temp("root4"), temp("from4"));
        fs::write(from.join("sr"), "bin").unwrap();
        let layout = install(&root, &from, Some(1000), None).unwrap();
        assert_eq!(fs::read_to_string(&layout.users).unwrap(), "1000\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&layout.config).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "config is private");
        }
        fs::remove_dir_all(root).ok();
        fs::remove_dir_all(from).ok();
    }

    #[test]
    fn the_service_counts_as_installed_from_sr_install_or_a_package() {
        let root = temp("installed");
        assert!(!service_installed(&root));
        let packaged = root.join(PACKAGED_UNIT).join(SERVICE);
        fs::create_dir_all(packaged.parent().unwrap()).unwrap();
        fs::write(&packaged, "[Unit]\n").unwrap();
        assert!(service_installed(&root));
        fs::remove_file(&packaged).unwrap();
        let own = Layout::new(&root).unit;
        fs::create_dir_all(own.parent().unwrap()).unwrap();
        fs::write(&own, "[Unit]\n").unwrap();
        assert!(service_installed(&root));
        fs::remove_dir_all(root).ok();
    }
}
