//! Fixes the app applies itself. Each one runs the same commands the docs tell a person to run,
//! with root rights obtained through polkit (`pkexec`) when the window is not already root.

use std::path::Path;
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    InstallIproute,
    InstallService,
    StartService,
    DisableLegacy,
}

impl Fix {
    pub fn label(self) -> &'static str {
        match self {
            Self::InstallIproute => "Install iproute2",
            Self::InstallService => "Install service",
            Self::StartService => "Start service",
            Self::DisableLegacy => "Move old scripts aside",
        }
    }
}

/// The command a fix runs, as program plus arguments.
pub fn command(fix: Fix, os_release: &str, bin_dir: &Path) -> Result<Vec<String>, String> {
    let owned = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect();
    match fix {
        Fix::InstallIproute => sr_install::distro::detect(os_release)
            .map(|pm| {
                pm.install_iproute_argv()
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect()
            })
            .ok_or_else(|| "This distribution is not recognised: install iproute2 by hand.".into()),
        Fix::InstallService | Fix::DisableLegacy => {
            let sr = bin_dir.join("sr");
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
            Ok(vec![sr.display().to_string(), sub.into()])
        }
        Fix::StartService => Ok(owned(&[
            "systemctl",
            "enable",
            "--now",
            sr_install::SERVICE,
        ])),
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
    let argv = elevated(command(fix, &os_release, &bin_dir)?, sr_platform::is_root())?;
    let out = Command::new(&argv[0])
        .args(&argv[1..])
        .output()
        .map_err(|e| format!("could not run {}: {e}", argv[0]))?;
    if out.status.success() {
        return Ok(format!("{}: done.", fix.label()));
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

    #[test]
    fn iproute_command_follows_the_distro() {
        let c = |os| command(Fix::InstallIproute, os, Path::new("/x")).unwrap();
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
    fn service_install_needs_the_sr_binary() {
        assert!(command(Fix::InstallService, "", Path::new("/nonexistent")).is_err());
    }
}
