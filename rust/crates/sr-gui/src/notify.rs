//! Desktop notifications through the platform's own tool, so there is no extra dependency.

use std::process::{Command, Stdio};

use crate::events::Event;

pub fn send(e: &Event) {
    let title = "Smart Routing";
    #[cfg(target_os = "linux")]
    let result = Command::new("notify-send")
        .args([
            "--app-name=Smart Routing",
            "--icon=network-wireless",
            title,
            &e.text,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("osascript")
        .args([
            "-e",
            &format!(
                "display notification \"{}\" with title \"{title}\"",
                e.text.replace('"', "")
            ),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let result: std::io::Result<std::process::Child> = {
        let _ = (title, e, Stdio::null(), Command::new("cmd"));
        Err(std::io::ErrorKind::Unsupported.into())
    };
    // A missing notification tool must never disturb the app.
    if let Ok(mut child) = result {
        std::thread::spawn(move || child.wait());
    }
}
