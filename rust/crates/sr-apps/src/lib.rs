//! Find the app behind a flow on Linux. The parsers take file contents, so they are unit tested;
//! the lookups read `/proc` only when a rule asks for them.

pub mod desktop;

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proto {
    Tcp,
    Udp,
}

/// A flow's owner as the kernel tables give it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub uid: u32,
    pub inode: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    /// Stable id: the systemd scope's app name, or the executable path.
    pub id: String,
    pub name: String,
    /// The executable's file name (`curl`, `firefox`). A program started from a terminal shares
    /// the terminal's scope, so rules also match on this.
    pub exe: String,
}

/// A hex address field from `/proc/net/*`: little-endian IPv4 or four little-endian IPv6 words.
fn parse_addr(text: &str) -> Option<SocketAddr> {
    let (ip, port) = text.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let ip = match ip.len() {
        8 => {
            let v = u32::from_str_radix(ip, 16).ok()?;
            IpAddr::V4(Ipv4Addr::from(v.swap_bytes()))
        }
        32 => {
            let mut bytes = [0u8; 16];
            for (i, chunk) in ip.as_bytes().chunks(8).enumerate() {
                let word = u32::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
                bytes[i * 4..i * 4 + 4].copy_from_slice(&word.to_ne_bytes());
            }
            IpAddr::V6(Ipv6Addr::from(bytes))
        }
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

/// The owner of the flow whose local port is `local_port` and whose peer is `remote`. An
/// unconnected UDP socket lists no peer, so it matches on its local port when nothing else does.
pub fn owner_in(table: &str, local_port: u16, remote: SocketAddr) -> Option<Owner> {
    let mut unconnected = None;
    for line in table.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (Some(local), Some(peer)) = (
            fields.get(1).and_then(|f| parse_addr(f)),
            fields.get(2).and_then(|f| parse_addr(f)),
        ) else {
            continue;
        };
        if local.port() != local_port {
            continue;
        }
        let owner = || {
            Some(Owner {
                uid: fields.get(7)?.parse().ok()?,
                inode: fields.get(9)?.parse().ok()?,
            })
        };
        if peer == remote {
            return owner();
        }
        if peer.ip().is_unspecified() && peer.port() == 0 && unconnected.is_none() {
            unconnected = owner();
        }
    }
    unconnected
}

/// The last component of the cgroup path, which names the systemd scope on a desktop session.
fn last_cgroup(text: &str) -> Option<&str> {
    text.lines()
        .filter_map(|l| l.split_once("::").map(|(_, path)| path.trim()))
        .rfind(|p| !p.is_empty())
}

/// `app-flatpak-org.mozilla.firefox-123.scope` -> `org.mozilla.firefox`,
/// `app-gnome-firefox-123.scope` -> `firefox`.
pub fn app_id_from_cgroup(text: &str) -> Option<String> {
    let path = last_cgroup(text)?;
    let unit = path.rsplit('/').next()?;
    let body = unit.strip_suffix(".scope").unwrap_or(unit);
    if let Some(rest) = body.strip_prefix("app-flatpak-") {
        let (id, _hash) = rest.rsplit_once('-')?;
        return (!id.is_empty()).then(|| id.to_owned());
    }
    let rest = body.strip_prefix("app-")?;
    let mut parts: Vec<&str> = rest.split('-').collect();
    while parts
        .last()
        .is_some_and(|p| p.chars().all(|c| c.is_ascii_digit()))
    {
        parts.pop();
    }
    if parts.len() > 1 && matches!(parts[0], "gnome" | "kde" | "snap") {
        parts.remove(0);
    }
    let id = parts.join("-");
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

/// `Name=` from the `[Desktop Entry]` group of a `.desktop` file.
pub fn desktop_name(text: &str) -> Option<String> {
    let mut in_group = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_group = line == "[Desktop Entry]";
            continue;
        }
        if in_group {
            if let Some(name) = line.strip_prefix("Name=") {
                let name = name.trim();
                if !name.is_empty() {
                    return Some(name.to_owned());
                }
            }
        }
    }
    None
}

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn uid_of(root: &Path, pid: &str) -> Option<u32> {
    let status = read(&root.join(pid).join("status"))?;
    status
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|l| l.split_whitespace().next())
        .and_then(|u| u.parse().ok())
}

/// Find the process that holds the socket inode, scanning only `uid`'s processes.
pub fn pid_for_inode(root: &Path, uid: u32, inode: u64) -> Option<u32> {
    let dirs = fs::read_dir(root).ok()?;
    let needle = format!("socket:[{inode}]");
    for entry in dirs.flatten() {
        let pid = entry.file_name().to_string_lossy().into_owned();
        if !pid.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if uid_of(root, &pid) != Some(uid) {
            continue;
        }
        let Ok(fds) = fs::read_dir(root.join(&pid).join("fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            if fs::read_link(fd.path())
                .ok()
                .is_some_and(|t| t == Path::new(&needle))
            {
                return pid.parse().ok();
            }
        }
    }
    None
}

/// The app's stable id from its cgroup, or the executable's path.
pub fn app_id(pid: u32) -> Option<String> {
    let base = Path::new("/proc").join(pid.to_string());
    if let Some(id) = read(&base.join("cgroup")).and_then(|t| app_id_from_cgroup(&t)) {
        return Some(id);
    }
    fs::read_link(base.join("exe")).ok().map(|p| {
        p.to_string_lossy()
            .trim_end_matches(" (deleted)")
            .to_owned()
    })
}

/// A name people know, from the app's `.desktop` file when one can be found.
fn display_name(id: &str, exe: &str) -> String {
    let names = [
        format!("/usr/share/applications/{id}.desktop"),
        format!("/var/lib/flatpak/exports/share/applications/{id}.desktop"),
        format!(
            "{}/.local/share/applications/{id}.desktop",
            std::env::var("HOME").unwrap_or_default()
        ),
    ];
    for path in names {
        if let Some(name) = read(Path::new(&path)).and_then(|t| desktop_name(&t)) {
            return name;
        }
    }
    Path::new(exe)
        .file_name()
        .map_or_else(|| id.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// Find the app behind a flow, if the kernel tables still know it.
pub fn lookup(proto: Proto, local_port: u16, remote: SocketAddr) -> Option<App> {
    let file = match (proto, remote.is_ipv4()) {
        (Proto::Tcp, true) => "/proc/net/tcp",
        (Proto::Tcp, false) => "/proc/net/tcp6",
        (Proto::Udp, true) => "/proc/net/udp",
        (Proto::Udp, false) => "/proc/net/udp6",
    };
    let table = read(Path::new(file))?;
    let owner = owner_in(&table, local_port, remote)?;
    let pid = pid_for_inode(Path::new("/proc"), owner.uid, owner.inode)?;
    let id = app_id(pid)?;
    let exe = fs::read_link(Path::new("/proc").join(pid.to_string()).join("exe"))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| id.clone());
    let base = Path::new(&exe)
        .file_name()
        .map_or_else(|| exe.clone(), |n| n.to_string_lossy().into_owned());
    Some(App {
        name: display_name(&id, &exe),
        exe: base,
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TCP: &str = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1F90 08080808:0050 01 00000000:00000000 00:00000000 00000000  1000        0 4242 1
   1: 0100007F:1F91 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 4343 1
";

    #[test]
    fn an_unconnected_udp_socket_matches_on_its_port_alone() {
        const UDP: &str = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
 100: 00000000:9C40 00000000:0000 07 00000000:00000000 00:00000000 00000000  1000        0 5151 2
";
        assert_eq!(
            owner_in(UDP, 40000, "1.1.1.1:53".parse().unwrap()),
            Some(Owner {
                uid: 1000,
                inode: 5151
            })
        );
        assert_eq!(owner_in(UDP, 40001, "1.1.1.1:53".parse().unwrap()), None);
    }

    #[test]
    fn finds_the_owner_by_local_port_and_peer() {
        let remote = "8.8.8.8:80".parse().unwrap();
        assert_eq!(
            owner_in(TCP, 8080, remote),
            Some(Owner {
                uid: 1000,
                inode: 4242
            })
        );
        assert_eq!(owner_in(TCP, 8080, "1.1.1.1:80".parse().unwrap()), None);
    }

    #[test]
    fn parses_ipv4_and_ipv6_addresses() {
        assert_eq!(
            parse_addr("0100007F:1F90").unwrap(),
            "127.0.0.1:8080".parse().unwrap()
        );
        // ::1 in the kernel's four-word little-endian layout.
        let v6 = parse_addr("00000000000000000000000001000000:0050").unwrap();
        assert_eq!(v6, "[::1]:80".parse().unwrap());
    }

    #[test]
    fn flatpak_and_desktop_scopes_give_an_app_id() {
        let flatpak = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-flatpak-org.mozilla.firefox-1234.scope\n";
        assert_eq!(
            app_id_from_cgroup(flatpak).as_deref(),
            Some("org.mozilla.firefox")
        );
        let gnome = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-firefox-99.scope\n";
        assert_eq!(app_id_from_cgroup(gnome).as_deref(), Some("firefox"));
        assert_eq!(app_id_from_cgroup("0::/init.scope\n"), None);
    }

    #[test]
    fn desktop_name_comes_from_the_entry_group() {
        assert_eq!(
            desktop_name("[Other]\nName=x\n[Desktop Entry]\nName=Firefox\n").as_deref(),
            Some("Firefox")
        );
        assert_eq!(desktop_name("[Other]\nName=x\n"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_socket_inode_is_found_in_the_users_processes() {
        let root = std::env::temp_dir().join(format!("sr-apps-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("123/fd")).unwrap();
        fs::write(
            root.join("123/status"),
            "Name:x\nUid:\t1000\t1000\t1000\t1000\n",
        )
        .unwrap();
        std::os::unix::fs::symlink("socket:[77]", root.join("123/fd/5")).unwrap();
        assert_eq!(pid_for_inode(&root, 1000, 77), Some(123));
        assert_eq!(pid_for_inode(&root, 1001, 77), None);
        fs::remove_dir_all(root).ok();
    }
}
