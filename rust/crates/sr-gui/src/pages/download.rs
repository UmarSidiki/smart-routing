use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{self, RichText, Ui};

use super::title;
use crate::backend::DownloadState;
use crate::model::Model;
use crate::theme;
use crate::view::{file_name_from_url, fmt_bytes, fmt_rate};
use crate::widgets::{card, muted, primary_button};

pub struct State {
    url: String,
    dir: String,
    off: BTreeSet<String>,
}

impl Default for State {
    fn default() -> Self {
        let dir = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(|h| PathBuf::from(h).join("Downloads"))
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            url: String::new(),
            dir: dir.display().to_string(),
            off: BTreeSet::new(),
        }
    }
}

pub fn show(ui: &mut Ui, m: &mut Model, st: &mut State) {
    title(
        ui,
        "Download",
        "Fetch one big file over all your connections at once, so a single download uses the sum of their speeds.",
    );
    let state = m.backend.download_state();
    let running = matches!(state, DownloadState::Running { .. });
    card(ui, |ui| {
        ui.label("Link to the file");
        ui.add_enabled(
            !running,
            egui::TextEdit::singleline(&mut st.url)
                .hint_text("https://example.com/big-file.iso")
                .desired_width(f32::INFINITY),
        );
        ui.label("Save into");
        ui.add_enabled(
            !running,
            egui::TextEdit::singleline(&mut st.dir).desired_width(f32::INFINITY),
        );
        ui.label("Use these connections");
        ui.horizontal_wrapped(|ui| {
            for name in m.link_names() {
                let mut on = !st.off.contains(&name);
                if ui
                    .add_enabled(!running, egui::Checkbox::new(&mut on, &name))
                    .changed()
                {
                    if on {
                        st.off.remove(&name);
                    } else {
                        st.off.insert(name);
                    }
                }
            }
        });
        let links: Vec<String> = m
            .link_names()
            .into_iter()
            .filter(|n| !st.off.contains(n) && usable(m, n))
            .collect();
        let ready = st.url.starts_with("http") && !links.is_empty();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(ready && !running, primary_button("Start download"))
                .clicked()
            {
                let dest = PathBuf::from(&st.dir).join(file_name_from_url(&st.url));
                m.backend.start_download(
                    ui.ctx().clone(),
                    st.url.trim().to_owned(),
                    dest,
                    links.clone(),
                );
            }
            if links.is_empty() {
                muted(ui, "No connection is online and selected.");
            } else if !st.url.starts_with("http") {
                muted(ui, "Paste an http:// or https:// link.");
            }
        });
    });
    progress(ui, &state);
}

/// Phone proxies are not interfaces the downloader can bind to.
fn usable(m: &Model, name: &str) -> bool {
    m.interface(name).is_some()
}

fn progress(ui: &mut Ui, state: &DownloadState) {
    match state {
        DownloadState::Idle => {}
        DownloadState::Running {
            done,
            total,
            started,
        } => card(ui, |ui| {
            let frac = if *total == 0 {
                0.0
            } else {
                *done as f32 / *total as f32
            };
            ui.add(egui::ProgressBar::new(frac).show_percentage().animate(true));
            let secs = started.elapsed().as_secs_f64().max(0.001);
            muted(
                ui,
                format!(
                    "{} of {} · {}",
                    fmt_bytes(*done),
                    fmt_bytes(*total),
                    fmt_rate(*done as f64 / secs)
                ),
            );
        }),
        DownloadState::Done {
            dest,
            bytes,
            secs,
            per_link,
        } => card(ui, |ui| {
            ui.label(
                RichText::new("Download finished")
                    .size(15.0)
                    .strong()
                    .color(theme::good()),
            );
            muted(
                ui,
                format!(
                    "{} in {:.1} s, average {}",
                    fmt_bytes(*bytes),
                    secs,
                    fmt_rate(*bytes as f64 / secs.max(0.001))
                ),
            );
            muted(ui, format!("Saved to {}", dest.display()));
            for (name, b) in per_link {
                muted(ui, format!("  {name}: {}", fmt_bytes(*b)));
            }
        }),
        DownloadState::Failed(e) => card(ui, |ui| {
            ui.label(
                RichText::new("Download failed")
                    .size(15.0)
                    .strong()
                    .color(theme::bad()),
            );
            ui.label(e);
        }),
    }
}
