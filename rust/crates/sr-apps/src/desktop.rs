//! Installed apps, from their `.desktop` files, so a person can pick an app by name instead of
//! typing an id. The parsers take file contents and are unit tested; the walk reads the
//! standard folders (system, user, Flatpak and Snap).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// The desktop file's id (`firefox`, `org.mozilla.firefox`). An app started from the menu
    /// runs in a systemd scope named after this id, which is how a rule finds its traffic.
    pub id: String,
    pub name: String,
    /// The program `Exec` starts, so a rule also matches the app when it is started from a
    /// terminal (where it shares the terminal's scope).
    pub exe: Option<String>,
    /// The icon name (or path) from `Icon`.
    pub icon: Option<String>,
    pub comment: Option<String>,
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// An `Exec` line split into words, with double quotes keeping spaces inside one word.
fn exec_words(exec: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in exec.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// The program an `Exec` line starts. `env VAR=x prog` gives `prog`; `flatpak run` gives the
/// `--command`, if any (otherwise the scope id is what identifies a Flatpak app).
pub fn program(exec: &str) -> Option<String> {
    let words = exec_words(exec);
    let mut i = 0;
    if words.first().map(|w| basename(w)) == Some("env") {
        i = 1;
        while words
            .get(i)
            .is_some_and(|w| w.contains('=') && !w.starts_with('-'))
        {
            i += 1;
        }
    }
    let first = basename(words.get(i)?);
    if first == "flatpak" {
        return words
            .iter()
            .find_map(|w| w.strip_prefix("--command="))
            .map(|c| basename(c).to_owned());
    }
    (!first.is_empty() && !first.starts_with('%')).then(|| first.to_owned())
}

/// One desktop entry, or `None` when it is not an app shown in menus.
pub fn parse(id: &str, text: &str) -> Option<Installed> {
    let mut in_entry = false;
    let (mut name, mut exec, mut icon, mut comment) = (None, None, None, None);
    let (mut app, mut hidden) = (false, false);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Type" => app = value == "Application",
            "Name" if name.is_none() => name = Some(value.to_owned()),
            "Exec" => exec = Some(value.to_owned()),
            "Icon" if !value.is_empty() => icon = Some(value.to_owned()),
            "Comment" if comment.is_none() && !value.is_empty() => {
                comment = Some(value.to_owned());
            }
            "NoDisplay" | "Hidden" if value == "true" => hidden = true,
            _ => {}
        }
    }
    if !app || hidden {
        return None;
    }
    Some(Installed {
        id: id.to_owned(),
        name: name.filter(|n| !n.is_empty())?,
        exe: exec.as_deref().and_then(program),
        icon,
        comment,
    })
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// The folders desktop files live in, most specific first (a user's own file overrides the
/// system one with the same id).
pub fn folders() -> Vec<PathBuf> {
    let home = home();
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".local/share")));
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut out: Vec<PathBuf> = data_home
        .into_iter()
        .map(|d| d.join("applications"))
        .collect();
    out.extend(
        data_dirs
            .split(':')
            .filter(|d| !d.is_empty())
            .map(|d| Path::new(d).join("applications")),
    );
    if let Some(h) = &home {
        out.push(h.join(".local/share/flatpak/exports/share/applications"));
    }
    out.push("/var/lib/flatpak/exports/share/applications".into());
    out.push("/var/lib/snapd/desktop/applications".into());
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

fn walk(dir: &Path, prefix: &str, seen: &mut HashSet<String>, out: &mut Vec<Installed>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let file = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() && prefix.is_empty() {
            // One level down, as menus do: `kde4/foo.desktop` has the id `kde4-foo`.
            walk(&path, &format!("{file}-"), seen, out);
            continue;
        }
        let Some(stem) = file.strip_suffix(".desktop") else {
            continue;
        };
        let id = format!("{prefix}{stem}");
        if !seen.insert(id.clone()) {
            continue;
        }
        if let Some(app) = fs::read_to_string(&path).ok().and_then(|t| parse(&id, &t)) {
            out.push(app);
        }
    }
}

/// Every app shown in menus, sorted by name.
pub fn installed() -> Vec<Installed> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in folders() {
        walk(&dir, "", &mut seen, &mut out);
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// A PNG file for an icon name, from the hicolor theme or pixmaps. Many apps ship only SVG
/// icons; those get `None` and the window draws initials instead.
pub fn icon_png(icon: &str) -> Option<PathBuf> {
    let direct = Path::new(icon);
    if direct.is_absolute() {
        return (direct.extension().is_some_and(|e| e == "png") && direct.is_file())
            .then(|| direct.to_owned());
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(h) = home() {
        roots.push(h.join(".local/share/icons/hicolor"));
        roots.push(h.join(".local/share/flatpak/exports/share/icons/hicolor"));
    }
    roots.push("/usr/share/icons/hicolor".into());
    roots.push("/var/lib/flatpak/exports/share/icons/hicolor".into());
    roots.push("/var/lib/snapd/desktop/icons".into());
    for size in ["48x48", "64x64", "32x32", "96x96", "128x128", "256x256"] {
        for root in &roots {
            let candidate = root.join(size).join("apps").join(format!("{icon}.png"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let pixmap = Path::new("/usr/share/pixmaps").join(format!("{icon}.png"));
    pixmap.is_file().then_some(pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_app_entry_and_ignores_other_groups_and_translations() {
        let text = "\
[Desktop Entry]
Type=Application
Name=Firefox
Name[de]=Feuerfuchs
Comment=Browse the web
Exec=/usr/lib/firefox/firefox %u
Icon=firefox

[Desktop Action new-window]
Name=New Window
Exec=/usr/lib/firefox/firefox --new-window %u
";
        let app = parse("firefox", text).unwrap();
        assert_eq!(app.name, "Firefox");
        assert_eq!(app.exe.as_deref(), Some("firefox"));
        assert_eq!(app.icon.as_deref(), Some("firefox"));
        assert_eq!(app.comment.as_deref(), Some("Browse the web"));
    }

    #[test]
    fn hidden_entries_and_links_are_not_apps() {
        assert!(parse(
            "x",
            "[Desktop Entry]\nType=Application\nName=X\nNoDisplay=true\n"
        )
        .is_none());
        assert!(parse("y", "[Desktop Entry]\nType=Link\nName=Y\n").is_none());
        assert!(
            parse("z", "[Desktop Entry]\nType=Application\n").is_none(),
            "no name"
        );
    }

    #[test]
    fn the_program_skips_env_and_reads_flatpak_commands() {
        assert_eq!(
            program("env GDK_BACKEND=x11 code --new").as_deref(),
            Some("code")
        );
        assert_eq!(
            program("/usr/bin/flatpak run --branch=stable --command=firefox org.mozilla.firefox")
                .as_deref(),
            Some("firefox")
        );
        assert_eq!(program("flatpak run org.example.App"), None);
        assert_eq!(program("\"/opt/My App/app\" %F").as_deref(), Some("app"));
        assert_eq!(program("steam %U").as_deref(), Some("steam"));
    }
}
