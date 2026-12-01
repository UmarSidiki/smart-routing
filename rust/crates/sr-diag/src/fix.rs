//! Fixes the app applies itself. Each one runs the same commands the docs tell a person to run,
//! with root rights obtained through polkit (`pkexec`) when the window is not already root.
//!
//! A fix must never run a binary that a normal user could replace: once installed, `sr` is
//! `/usr/local/bin/sr` and must be owned by root. The copy next to the window is used only for
//! the very first install, before an owned one exists.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    InstallIproute,
    InstallService,
    StartService,
    RestartService,
    DisableLegacy,
}

impl Fix {
    pub fn label(self) -> &'static str {
        match self {
            Self::InstallIproute => "Install iproute2",
            Self::InstallService => "Install service",
            Self::StartService => "Start service",
            Self::RestartService => "Restart service",
            Self::DisableLegacy => "Move old scripts aside",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SrChoice {
    /// `/usr/local/bin/sr`, owned by root.
    Trusted,
    /// The copy beside the window, used only because nothing is installed yet.
    Bundled,
    /// Something is at the installed path but a normal user owns it.
    Unsafe,
}

#[cfg(unix)]
fn is_root_owned(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    path.metadata().is_ok_and(|m| m.uid() == 0)
}

#[cfg(not(unix))]
fn is_root_owned(_: &Path) -> bool {
    false
}

fn choose_sr(bin_dir: &Path, installed: &Path) -> (PathBuf, SrChoice) {
    if installed.is_file() {
        let choice = if is_root_owned(installed) {
            SrChoice::Trusted
        } else {
            SrChoice::Unsafe
        };
        return (installed.to_owned(), choice);
    }
    (bin_dir.join("sr"), SrChoice::Bundled)
}

/// The command a fix runs, as program plus arguments, and whether the bundled `sr` was used.
pub fn command(fix: Fix, os_release: &str, bin_dir: &Path) -> Result<(Vec<String>, bool), String> {
    command_with(fix, os_release, bin_dir, Path::new("/usr/local/bin/sr"))
}

fn command_with(
    fix: Fix,
    os_release: &str,
    bin_dir: &Path,
    installed: &Path,
) -> Result<(Vec<String>, bool), String> {
    let owned = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect();
    match fix {
        Fix::InstallIproute => sr_install::distro::detect(os_release)
            .map(|pm| {
                (
                    pm.install_iproute_argv()
                        .iter()
                        .map(|s| (*s).to_owned())
                        .collect(),
                    false,
                )
            })
            .ok_or_else(|| "This distribution is not recognised: install iproute2 by hand.".into()),
        Fix::InstallService | Fix::DisableLegacy => {
            let (sr, choice) = choose_sr(bin_dir, installed);
            match choice {
                SrChoice::Unsafe => Err(format!(
                    "{} is not owned by root, so it will not be run as root. Reinstall with `sudo sr install`.",
                    sr.display()
                )),
                _ => {
                    if !sr.is_file() {
                        return Err(format!(
                            "`sr` was not found next to the app ({}).",
                            sr.display()
                        ));
                    }
                    let sub = if fix == Fix::InstallService {
                        "install"
                    } else {
                        "disable-legacy"
                    };
                    Ok((
                        vec![sr.display().to_string(), sub.into()],
                        choice == SrChoice::Bundled,
                    ))
                }
            }
        }
        Fix::StartService => Ok((
            owned(&["systemctl", "enable", "--now", sr_install::SERVICE]),
            false,
        )),
        Fix::RestartService => Ok((owned(&["systemctl", "restart", sr_install::SERVICE]), false)),
    }
}

/// Put `pkexec` in front unless already root.
fn elevated(argv: Vec<String>, is_root: bool) -> Result<Vec<String>, String> {
    if is_root {
        return Ok(argv);
    }
    let found = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("pkexec").is_file()));
    if !found {
        return Err(format!(
            "Needs root and `pkexec` is not installed. Run as root: {}",
            argv.join(" ")
        ));
    }
    Ok(std::iter::once("pkexec".to_owned()).chain(argv).collect())
}

pub fn apply(fix: Fix) -> Result<String, String> {
    let os_release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let bin_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let (argv, bundled) = command(fix, &os_release, &bin_dir)?;
    let argv = elevated(argv, sr_platform::is_root())?;
    let out = Command::new(&argv[0])
        .args(&argv[1..])
        .output()
        .map_err(|e| format!("could not run {}: {e}", argv[0]))?;
    if out.status.success() {
        let mut done = format!("{}: done.", fix.label());
        if bundled {
            done.push_str(" Used the copy that came with the app for the first install; later fixes use /usr/local/bin/sr.");
        }
        return Ok(done);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let text = err.trim();
    Err(if text.is_empty() {
        format!("{} failed (cancelled or denied).", fix.label())
    } else {
        text.lines().last().unwrap_or(text).to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sr-fix-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn iproute_command_follows_the_distro() {
        let c = |os| command(Fix::InstallIproute, os, Path::new("/x")).unwrap().0;
        assert_eq!(c("ID=ubuntu\n")[0], "apt-get");
        assert_eq!(c("ID=cachyos\nID_LIKE=arch\n")[0], "pacman");
        assert_eq!(c("ID=fedora\n")[1], "install");
        assert!(command(Fix::InstallIproute, "ID=plan9\n", Path::new("/x")).is_err());
    }

    #[test]
    fn root_runs_directly_and_others_need_pkexec() {
        assert_eq!(elevated(vec!["ls".into()], true).unwrap(), vec!["ls"]);
    }

    #[test]
    fn a_missing_install_uses_the_bundled_copy_once() {
        let dir = temp("bundled");
        let installed = dir.join("nonexistent");
        let (path, choice) = choose_sr(&dir, &installed);
        assert_eq!(choice, SrChoice::Bundled);
        assert_eq!(path, dir.join("sr"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_user_owned_file_at_the_installed_path_is_refused() {
        let dir = temp("unsafe");
        let installed = dir.join("sr");
        std::fs::write(&installed, "bin").unwrap();
        let (path, choice) = choose_sr(&dir, &installed);
        assert_eq!(choice, SrChoice::Unsafe);
        assert_eq!(path, installed);
        assert!(command_with(Fix::InstallService, "", &dir, &installed).is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn service_install_needs_an_sr_to_run() {
        let dir = temp("missing");
        let installed = dir.join("sr");
        assert!(command_with(Fix::InstallService, "", &dir, &installed).is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn start_and_restart_never_need_the_sr_binary() {
        for (fix, verb) in [
            (Fix::StartService, "--now"),
            (Fix::RestartService, "restart"),
        ] {
            let (argv, bundled) =
                command_with(fix, "", Path::new("/nonexistent"), Path::new("/none")).unwrap();
            assert_eq!(argv[0], "systemctl");
            assert!(argv.iter().any(|a| a == verb), "{argv:?}");
            assert!(!bundled);
        }
    }
}
