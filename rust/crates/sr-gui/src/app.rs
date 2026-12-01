use std::time::Duration;

use eframe::egui::{self, RichText};

use crate::model::Model;
use crate::pages::{download, home, proxy, settings};
use crate::theme;
use crate::widgets::dot;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Proxy,
    Download,
    Settings,
}

const NAV: [(Page, &str); 4] = [
    (Page::Home, "Home"),
    (Page::Proxy, "Proxy"),
    (Page::Download, "Download"),
    (Page::Settings, "Settings"),
];

pub struct App {
    model: Option<Model>,
    page: Page,
    proxy: proxy::State,
    download: download::State,
}

impl App {
    pub fn new() -> Self {
        Self {
            model: None,
            page: Page::Home,
            proxy: proxy::State::default(),
            download: download::State::default(),
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, proxy_on: bool) {
        ui.add_space(8.0);
        ui.label(RichText::new("Smart Routing").size(20.0).strong());
        ui.label(
            RichText::new("All your internet, at once")
                .small()
                .color(theme::MUTED),
        );
        ui.add_space(14.0);
        for (page, label) in NAV {
            let selected = self.page == page;
            let text = RichText::new(label).size(16.0);
            let button = egui::Button::new(if selected {
                text.strong().color(theme::ACCENT)
            } else {
                text
            })
            .fill(if selected {
                theme::ACCENT.gamma_multiply(0.15)
            } else {
                egui::Color32::TRANSPARENT
            })
            .stroke(egui::Stroke::NONE);
            if ui.add_sized([ui.available_width(), 38.0], button).clicked() {
                self.page = page;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .small()
                    .color(theme::MUTED),
            );
            ui.horizontal(|ui| {
                dot(ui, if proxy_on { theme::GOOD } else { theme::MUTED });
                ui.label(
                    RichText::new(if proxy_on {
                        "Proxy running"
                    } else {
                        "Proxy stopped"
                    })
                    .small()
                    .color(theme::MUTED),
                );
            });
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let model = self.model.get_or_insert_with(|| Model::new(ctx.clone()));
        model.refresh();
        let proxy_on = model.backend.proxy_listen().is_some();
        egui::Panel::left("nav")
            .exact_size(190.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::SIDEBAR).inner_margin(14))
            .show(ui, |ui| self.sidebar(ui, proxy_on));
        let model = self.model.as_mut().expect("created above");
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(24))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| match self.page {
                        Page::Home => home::show(ui, model),
                        Page::Proxy => proxy::show(ui, model, &mut self.proxy),
                        Page::Download => download::show(ui, model, &mut self.download),
                        Page::Settings => settings::show(ui, model),
                    });
            });
        // Rates are redrawn from fresh snapshots; this keeps animations and counters moving.
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}
