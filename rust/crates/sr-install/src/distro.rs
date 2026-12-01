//! The only runtime dependency is `ip` (iproute2). If it is missing, say how to get it.

use std::env;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageManager {
    Apt,
    Dnf,
    Zypper,
    Apk,
    Pacman,
}

impl PackageManager {
    /// Shell command that installs iproute2 on this family.
    pub fn install_iproute(self) -> &'static str {
        match self {
            Self::Apt => "sudo apt install iproute2",
            Self::Dnf => "sudo dnf install iproute",
            Self::Zypper => "sudo zypper install iproute2",
            Self::Apk => "doas apk add iproute2",
            Self::Pacman => "sudo pacman -S iproute2",
        }
    }
}

impl PackageManager {
    /// The same install as an argument list, for running as root without a shell.
    pub fn install_iproute_argv(self) -> Vec<&'static str> {
        match self {
            Self::Apt => vec!["apt-get", "install", "-y", "iproute2"],
            Self::Dnf => vec!["dnf", "install", "-y", "iproute"],
            Self::Zypper => vec!["zypper", "--non-interactive", "install", "iproute2"],
            Self::Apk => vec!["apk", "add", "iproute2"],
            Self::Pacman => vec!["pacman", "-S", "--noconfirm", "iproute2"],
        }
    }
}

fn from_id(id: &str) -> Option<PackageManager> {
    Some(match id {
        "debian" | "ubuntu" | "linuxmint" | "pop" | "raspbian" | "kali" | "elementary" => {
            PackageManager::Apt
        }
        "fedora" | "rhel" | "centos" | "rocky" | "almalinux" | "amzn" | "nobara" => {
            PackageManager::Dnf
        }
        "opensuse" | "opensuse-leap" | "opensuse-tumbleweed" | "sles" | "suse" => {
            PackageManager::Zypper
        }
        "alpine" | "postmarketos" => PackageManager::Apk,
        "arch" | "manjaro" | "endeavouros" | "cachyos" | "garuda" | "artix" => {
            PackageManager::Pacman
        }
        _ => return None,
    })
}

/// Pick a package manager from `/etc/os-release` text: `ID` first, then each word of `ID_LIKE`.
pub fn detect(os_release: &str) -> Option<PackageManager> {
    let value = |key: &str| {
        os_release.lines().find_map(|l| {
            l.strip_prefix(key)?
                .strip_prefix('=')
                .map(|v| v.trim().trim_matches(['"', '\'']).to_owned())
        })
    };
    let id = value("ID").and_then(|id| from_id(&id));
    id.or_else(|| value("ID_LIKE")?.split_whitespace().find_map(from_id))
}

pub fn ip_installed() -> bool {
    let found = |dir: &Path| dir.join("ip").is_file();
    env::var_os("PATH").is_some_and(|p| env::split_paths(&p).any(|d| found(&d)))
        || ["/sbin", "/usr/sbin", "/bin"]
            .iter()
            .any(|d| found(Path::new(d)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_by_id_and_by_id_like() {
        assert_eq!(
            detect("ID=ubuntu\nID_LIKE=debian\n"),
            Some(PackageManager::Apt)
        );
        assert_eq!(
            detect("NAME=\"Fedora\"\nID=fedora\n"),
            Some(PackageManager::Dnf)
        );
        assert_eq!(
            detect("ID=cachyos\nID_LIKE=\"arch\"\n"),
            Some(PackageManager::Pacman)
        );
        assert_eq!(
            detect("ID=weirdspin\nID_LIKE=\"ubuntu debian\"\n"),
            Some(PackageManager::Apt)
        );
        assert_eq!(
            detect("ID=\"opensuse-tumbleweed\"\n"),
            Some(PackageManager::Zypper)
        );
        assert_eq!(detect("ID=alpine\n"), Some(PackageManager::Apk));
        assert_eq!(detect("ID=nixos\n"), None);
    }

    #[test]
    fn hints_name_the_right_package() {
        assert!(PackageManager::Dnf.install_iproute().ends_with("iproute"));
        assert!(PackageManager::Apt.install_iproute().ends_with("iproute2"));
    }
}
