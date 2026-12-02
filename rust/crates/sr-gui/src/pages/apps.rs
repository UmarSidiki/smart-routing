//! Apps: choose which connections an app may use, picked from the apps installed here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText, TextureHandle, Ui};
use sr_api::LinkSnapshot;
use sr_apps::desktop::{self, Installed};
use sr_config::{AppRule, SharingMode};

use super::title;
use crate::icons;
use crate::model::Model;
use crate::theme;
use crate::widgets::{
    avatar, card, danger_button, muted, primary_button, search_box, secondary_button, section,
};

const ROW: f32 = 50.0;
const ICON: f32 = 32.0;

#[derive(Default)]
pub struct State {
    /// The installed apps, read on a background thread the first time the page opens.
    installed: Arc<Mutex<Option<Vec<Installed>>>>,
    started: bool,
    search: String,
    program: String,
    icons: HashMap<String, Option<TextureHandle>>,
    editing: Option<Editing>,
}

struct Editing {
    id: String,
    exe: Option<String>,
    name: String,
    icon: Option<String>,
    /// Connection keys the app may use; empty means every connection.
    connections: Vec<String>,
    backup: Option<String>,
    limit: f64,
    existing: bool,
}

pub fn show(ui: &mut Ui, m: &mut Model, st: &mut State) {
    title(
        ui,
        "Apps",
        "Choose which connections an app may use. Apps without a rule use every connection.",
    );
    load(m, st);
    if m.mode() != SharingMode::Vpn {
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(icons::INFO).color(theme::warn()));
                ui.label(
                    RichText::new(
                        "App rules work in VPN mode. In route mode, or with sharing off, every app goes the same way.",
                    )
                    .color(theme::warn()),
                );
            });
            if ui.add(primary_button("Switch to VPN mode")).clicked() {
                m.set_mode(SharingMode::Vpn);
            }
        });
    }
    rules(ui, m, st);
    picker(ui, m, st);
    editor(ui, m, st);
}

fn load(m: &Model, st: &mut State) {
    if st.started {
        return;
    }
    st.started = true;
    if m.is_demo() {
        *st.installed.lock().unwrap_or_else(|e| e.into_inner()) = Some(demo_apps());
        return;
    }
    let slot = Arc::clone(&st.installed);
    let ctx = m.ctx.clone();
    std::thread::spawn(move || {
        let apps = desktop::installed();
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(apps);
        ctx.request_repaint();
    });
}

fn installed(st: &State) -> Option<Vec<Installed>> {
    st.installed
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// The app's icon as a texture, loaded the first time it is drawn; `None` draws initials.
fn icon(ui: &Ui, st: &mut State, name: Option<&str>) -> Option<TextureHandle> {
    let name = name?;
    if let Some(cached) = st.icons.get(name) {
        return cached.clone();
    }
    let texture = desktop::icon_png(name)
        .and_then(|path| image::open(path).ok())
        .map(|img| {
            let img = img
                .resize(64, 64, image::imageops::FilterType::Triangle)
                .to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            ui.ctx().load_texture(
                format!("app-icon-{name}"),
                pixels,
                egui::TextureOptions::LINEAR,
            )
        });
    st.icons.insert(name.to_owned(), texture.clone());
    texture
}

fn app_icon(ui: &mut Ui, st: &mut State, icon_name: Option<&str>, label: &str, size: f32) {
    match icon(ui, st, icon_name) {
        Some(texture) => {
            ui.add(egui::Image::new((texture.id(), egui::vec2(size, size))));
        }
        None => {
            avatar(ui, label, size);
        }
    }
}

/// A connection key in words: the name people gave it, else the network or adapter.
fn name_of(stats: &[LinkSnapshot], key: &str) -> String {
    stats
        .iter()
        .find(|s| s.network.as_deref() == Some(key) || s.name == key)
        .map_or_else(
            || key.to_owned(),
            |s| s.display_name.clone().unwrap_or_else(|| s.name.clone()),
        )
}

fn summary(stats: &[LinkSnapshot], rule: &AppRule) -> String {
    let mut parts = Vec::new();
    if rule.connections.is_empty() {
        parts.push("Every connection".to_owned());
    } else {
        let names: Vec<String> = rule.connections.iter().map(|k| name_of(stats, k)).collect();
        parts.push(format!("Only {}", names.join(", ")));
    }
    if let Some(b) = &rule.backup {
        parts.push(format!("backup {}", name_of(stats, b)));
    }
    if rule.limit_mbit > 0.0 {
        parts.push(format!("cap {:.0} Mbit/s", rule.limit_mbit));
    }
    parts.join(" · ")
}

fn stats(m: &Model) -> Vec<LinkSnapshot> {
    m.snapshot
        .as_ref()
        .map(|s| s.stats.iter().filter(|l| l.present).cloned().collect())
        .unwrap_or_default()
}

fn rules(ui: &mut Ui, m: &mut Model, st: &mut State) {
    let stats = stats(m);
    let apps = installed(st).unwrap_or_default();
    section(ui, "Your rules", None, |ui| {
        if m.store.config.apps.is_empty() {
            muted(
                ui,
                "No rules yet. Pick an app below to choose the connections it may use.",
            );
            return;
        }
        let mut remove = None;
        let list = m.store.config.apps.clone();
        for (i, rule) in list.iter().enumerate() {
            let app = apps.iter().find(|a| a.id == rule.id);
            let name = app.map_or_else(|| rule.id.clone(), |a| a.name.clone());
            let icon_name = app.and_then(|a| a.icon.clone());
            ui.horizontal(|ui| {
                app_icon(ui, st, icon_name.as_deref(), &name, ICON);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(&name).font(egui::FontId::new(14.5, theme::semibold())));
                    ui.add(
                        egui::Label::new(
                            RichText::new(summary(&stats, rule))
                                .small()
                                .color(theme::muted()),
                        )
                        .truncate(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(danger_button("Remove")).clicked() {
                        remove = Some(i);
                    }
                    if ui.add(secondary_button("Edit")).clicked() {
                        st.editing = Some(Editing {
                            id: rule.id.clone(),
                            exe: rule.exe.clone(),
                            name: name.clone(),
                            icon: icon_name.clone(),
                            connections: rule.connections.clone(),
                            backup: rule.backup.clone(),
                            limit: rule.limit_mbit,
                            existing: true,
                        });
                    }
                });
            });
            ui.add_space(2.0);
        }
        if let Some(i) = remove {
            m.store.config.apps.remove(i);
            m.store.save();
        }
    });
}

fn picker(ui: &mut Ui, m: &mut Model, st: &mut State) {
    let apps = installed(st);
    section(
        ui,
        "Add an app",
        Some("The apps installed on this computer. Pick one to choose its connections."),
        |ui| {
            search_box(ui, &mut st.search, "Search apps");
            ui.add_space(4.0);
            let Some(apps) = apps else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    muted(ui, "Reading the installed apps…");
                });
                return;
            };
            let needle = st.search.trim().to_lowercase();
            let shown: Vec<&Installed> = apps
                .iter()
                .filter(|a| {
                    needle.is_empty()
                        || a.name.to_lowercase().contains(&needle)
                        || a.id.to_lowercase().contains(&needle)
                        || a.exe.as_deref().is_some_and(|e| e.contains(&needle))
                })
                .collect();
            if shown.is_empty() {
                muted(ui, "No installed app matches. A program started from a terminal can be added below.");
            }
            egui::ScrollArea::vertical()
                .max_height(ROW * 7.5)
                .auto_shrink([false, true])
                .show_rows(ui, ROW, shown.len(), |ui, range| {
                    for app in &shown[range] {
                        app_row(ui, m, st, app);
                    }
                });
            ui.separator();
            ui.label(RichText::new("A program started from a terminal").strong());
            muted(
                ui,
                "For tools such as curl, aria2c or git, type the program's name.",
            );
            ui.horizontal(|ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut st.program)
                        .hint_text("program name, e.g. aria2c")
                        .desired_width(240.0),
                );
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let program = st.program.trim().to_owned();
                if (ui
                    .add_enabled(!program.is_empty(), primary_button("Choose connections"))
                    .clicked()
                    || enter)
                    && !program.is_empty()
                {
                    open(m, st, program.clone(), Some(program.clone()), program, None);
                    st.program.clear();
                }
            });
        },
    );
}

fn app_row(ui: &mut Ui, m: &mut Model, st: &mut State, app: &Installed) {
    let has_rule = m.store.config.apps.iter().any(|r| r.id == app.id);
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ROW - 4.0),
        egui::Sense::click(),
    );
    if resp.hovered() {
        ui.painter().rect_filled(rect, 8, theme::bg());
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(8.0, 6.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    app_icon(&mut child, st, app.icon.as_deref(), &app.name, ICON);
    child.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add(egui::Label::new(RichText::new(&app.name).strong()).truncate());
        let line = app.comment.clone().unwrap_or_else(|| app.id.clone());
        ui.add(egui::Label::new(RichText::new(line).small().color(theme::muted())).truncate());
    });
    child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if has_rule {
            ui.label(RichText::new(format!("{}  Has a rule", icons::CHECK)).color(theme::good()));
        } else {
            ui.label(
                RichText::new(icons::PLUS_CIRCLE)
                    .size(18.0)
                    .color(theme::accent()),
            );
        }
    });
    if resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        match m.store.config.apps.iter().find(|r| r.id == app.id).cloned() {
            Some(rule) => {
                st.editing = Some(Editing {
                    id: rule.id,
                    exe: rule.exe.or_else(|| app.exe.clone()),
                    name: app.name.clone(),
                    icon: app.icon.clone(),
                    connections: rule.connections,
                    backup: rule.backup,
                    limit: rule.limit_mbit,
                    existing: true,
                });
            }
            None => open(
                m,
                st,
                app.id.clone(),
                app.exe.clone(),
                app.name.clone(),
                app.icon.clone(),
            ),
        }
    }
}

fn open(
    m: &Model,
    st: &mut State,
    id: String,
    exe: Option<String>,
    name: String,
    icon: Option<String>,
) {
    let existing = m.store.config.apps.iter().find(|r| r.id == id).cloned();
    st.editing = Some(Editing {
        connections: existing
            .as_ref()
            .map(|r| r.connections.clone())
            .unwrap_or_default(),
        backup: existing.as_ref().and_then(|r| r.backup.clone()),
        limit: existing.as_ref().map_or(0.0, |r| r.limit_mbit),
        existing: existing.is_some(),
        id,
        exe,
        name,
        icon,
    });
}

/// One rule, edited in a dialog: tick the connections, pick a backup, set a cap.
fn editor(ui: &mut Ui, m: &mut Model, st: &mut State) {
    let Some(mut ed) = st.editing.take() else {
        return;
    };
    let stats = stats(m);
    let key = |s: &LinkSnapshot| s.network.clone().unwrap_or_else(|| s.name.clone());
    let (mut save, mut remove, mut close) = (false, false, false);
    let modal = egui::Modal::new(egui::Id::unique("app-rule")).show(ui.ctx(), |ui| {
        ui.set_width(460.0);
        ui.horizontal(|ui| {
            app_icon(ui, st, ed.icon.as_deref(), &ed.name, 40.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(&ed.name).font(egui::FontId::new(18.0, theme::semibold())));
                ui.label(RichText::new(&ed.id).small().color(theme::muted()));
            });
        });
        ui.add_space(8.0);
        ui.label(RichText::new("Connections it may use").strong());
        muted(
            ui,
            "With none ticked it uses every connection. A ticked connection that is offline keeps the app waiting for it (or its backup).",
        );
        let mut keys: Vec<(String, String)> = stats.iter().map(|s| (key(s), name_of(&stats, &key(s)))).collect();
        for k in &ed.connections {
            if !keys.iter().any(|(key, _)| key == k) {
                keys.push((k.clone(), format!("{k} (not connected)")));
            }
        }
        for (k, label) in &keys {
            let mut ticked = ed.connections.contains(k);
            let color = stats
                .iter()
                .find(|s| &key(s) == k)
                .and_then(|s| s.color.as_deref().map(theme::swatch))
                .unwrap_or_else(theme::muted);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut ticked, "").changed() {
                    if ticked {
                        ed.connections.push(k.clone());
                        if ed.backup.as_deref() == Some(k.as_str()) {
                            ed.backup = None;
                        }
                    } else {
                        ed.connections.retain(|c| c != k);
                    }
                }
                ui.label(RichText::new("●").color(color));
                ui.label(label);
            });
        }
        ui.add_space(6.0);
        egui::Grid::new("app-rule-grid")
            .num_columns(2)
            .spacing([16.0, 10.0])
            .show(ui, |ui| {
                ui.label("Backup");
                let chosen = ed
                    .backup
                    .as_deref()
                    .map_or_else(|| "None".to_owned(), |b| name_of(&stats, b));
                ui.add_enabled_ui(!ed.connections.is_empty(), |ui| {
                    egui::ComboBox::from_id_salt("backup")
                        .selected_text(chosen)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(ed.backup.is_none(), "None").clicked() {
                                ed.backup = None;
                            }
                            for (k, label) in keys.iter().filter(|(k, _)| !ed.connections.contains(k)) {
                                if ui
                                    .selectable_label(ed.backup.as_deref() == Some(k.as_str()), label)
                                    .clicked()
                                {
                                    ed.backup = Some(k.clone());
                                }
                            }
                        });
                });
                ui.end_row();
                ui.label("Speed cap");
                ui.add(
                    egui::DragValue::new(&mut ed.limit)
                        .range(0.0..=10_000.0)
                        .speed(1.0)
                        .custom_formatter(|v, _| {
                            if v == 0.0 {
                                "No cap".into()
                            } else {
                                format!("{v:.0} Mbit/s")
                            }
                        }),
                );
                ui.end_row();
            });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.add(primary_button("Save")).clicked() {
                save = true;
            }
            if ui.add(secondary_button("Cancel")).clicked() {
                close = true;
            }
            if ed.existing {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(danger_button("Remove rule")).clicked() {
                        remove = true;
                    }
                });
            }
        });
    });
    if save {
        let rule = AppRule {
            id: ed.id.clone(),
            exe: ed.exe.clone(),
            connections: ed.connections.clone(),
            backup: ed.backup.clone().filter(|_| !ed.connections.is_empty()),
            limit_mbit: ed.limit,
        };
        match m.store.config.apps.iter_mut().find(|r| r.id == rule.id) {
            Some(existing) => *existing = rule,
            None => m.store.config.apps.push(rule),
        }
        m.store.save();
        return;
    }
    if remove {
        m.store.config.apps.retain(|r| r.id != ed.id);
        m.store.save();
        return;
    }
    if !close && !modal.should_close() {
        st.editing = Some(ed);
    }
}

fn demo_apps() -> Vec<Installed> {
    [
        (
            "org.mozilla.firefox",
            "Firefox",
            "firefox",
            "Browse the web",
        ),
        ("steam", "Steam", "steam", "Games and their updates"),
        (
            "org.qbittorrent.qBittorrent",
            "qBittorrent",
            "qbittorrent",
            "Download torrents",
        ),
        ("code", "Visual Studio Code", "code", "Edit code"),
        ("org.telegram.desktop", "Telegram", "Telegram", "Chat"),
        ("discord", "Discord", "Discord", "Voice and text chat"),
        ("org.kde.dolphin", "Dolphin", "dolphin", "Files"),
    ]
    .into_iter()
    .map(|(id, name, exe, comment)| Installed {
        id: id.into(),
        name: name.into(),
        exe: Some(exe.into()),
        icon: None,
        comment: Some(comment.into()),
    })
    .collect()
}
