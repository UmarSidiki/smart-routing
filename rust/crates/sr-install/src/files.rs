use std::path::Path;

/// Runs the daemon as root, since it edits routes, and restarts it if it fails.
pub fn systemd_unit(bin_dir: &Path) -> String {
    format!(
        "[Unit]\n\
         Description=Smart Routing multipath bandwidth bonding\n\
         After=network-online.target\n\
         Wants=network-online.target\n\n\
         [Service]\n\
         ExecStart={0}/sr daemon\n\
         ExecStopPost={0}/sr cleanup\n\
         Restart=on-failure\n\
         RestartSec=3\n\
         NoNewPrivileges=true\n\
         ProtectSystem=strict\n\
         ReadWritePaths=/etc/smart-routing\n\
         StateDirectory=smart-routing\n\
         RuntimeDirectory=smart-routing\n\
         ProtectHome=true\n\
         PrivateTmp=true\n\
         CapabilityBoundingSet=CAP_NET_ADMIN CAP_NET_RAW CAP_NET_BIND_SERVICE CAP_SYS_PTRACE CAP_DAC_READ_SEARCH\n\
         DeviceAllow=/dev/net/tun rw\n\n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        bin_dir.display()
    )
}

/// The logo, the same file the window draws in its sidebar.
pub const ICON_SVG: &str = include_str!("../../sr-gui/assets/logo.svg");

pub fn desktop_entry(bin_dir: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Smart Routing\n\
         Comment=Combine several internet connections\n\
         Exec={}/smart-routing-gui\n\
         Icon=smart-routing\n\
         Categories=Network;\n\
         Terminal=false\n",
        bin_dir.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_runs_the_daemon_from_the_bin_dir() {
        let u = systemd_unit(Path::new("/opt/x"));
        assert!(u.contains("ExecStart=/opt/x/sr daemon\n"));
        assert!(u.contains("ExecStopPost=/opt/x/sr cleanup\n"));
        assert!(u.contains("WantedBy=multi-user.target"));
    }

    #[test]
    fn desktop_entry_is_a_valid_application() {
        let d = desktop_entry(Path::new("/usr/local/bin"));
        assert!(d.starts_with("[Desktop Entry]\nType=Application\n"));
        assert!(d.contains("Exec=/usr/local/bin/smart-routing-gui\n"));
        assert!(d.contains("Icon=smart-routing\n"));
        assert!(ICON_SVG.starts_with("<svg"));
    }

    /// The .deb/.rpm/AppImage ship copies of these files; they must not drift from `sr install`.
    #[test]
    fn packaged_files_match_what_install_writes() {
        let unit = include_str!("../../../../packaging/linux/smart-routing.service");
        assert_eq!(unit, systemd_unit(Path::new("/usr/bin")));
        let desktop = include_str!("../../../../packaging/linux/smart-routing.desktop");
        let expected = desktop_entry(Path::new("/usr/bin")).replace("Exec=/usr/bin/", "Exec=");
        assert_eq!(desktop, expected);
    }
}
