use std::time::Duration;

use eframe::egui::{self, RichText};

use crate::icons;
use crate::model::Model;
use crate::pages::{activity, download, health, home, proxy, settings, speed};
use crate::theme;
use crate::widgets::dot;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Proxy,
    Download,
    Speed,
    Health,
    Activity,
    Settings,
}

const NAV: [(Page, &str, &str); 7] = [
    (Page::Home, icons::HOUSE, "Home"),
    (Page::Proxy, icons::GLOBE_HEMISPHERE_WEST, "Proxy"),
    (Page::Download, icons::DOWNLOAD_SIMPLE, "Download"),
    (Page::Speed, icons::GAUGE, "Speed test"),
    (Page::Health, icons::HEARTBEAT, "Health"),
    (Page::Activity, icons::LIST_BULLETS, "Activity"),
    (Page::Settings, icons::GEAR, "Settings"),
];

pub struct App {
    model: Option<Model>,
    page: Page,
    proxy: proxy::State,
    download: download::State,
    health: health::State,
}

impl App {
    pub fn new() -> Self {
        Self {
            model: None,
            page: start_page(),
            proxy: proxy::State::default(),
            download: download::State::default(),
            health: health::State::default(),
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, proxy_on: bool) {
        ui.add_space(8.0);
        ui.label(RichText::new("Smart Routing").font(egui::FontId::new(20.0, theme::semibold())));
        ui.label(
            RichText::new("All your internet, at once")
                .small()
                .color(theme::MUTED),
        );
        ui.add_space(14.0);
        for (page, icon, label) in NAV {
            if nav_item(ui, icon, label, self.page == page) {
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
            .exact_size(200.0)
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
                        Page::Speed => speed::show(ui, model),
                        Page::Health => health::show(ui, model, &mut self.health),
                        Page::Activity => activity::show(ui, model),
                        Page::Settings => settings::show(ui, model),
                    });
            });
        // Rates are redrawn from fresh snapshots; this keeps animations and counters moving.
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

/// `--page health` opens that page first; handy for screenshots and support.
fn start_page() -> Page {
    let wanted = std::env::args().skip_while(|a| a != "--page").nth(1);
    NAV.iter()
        .find(|(_, _, label)| {
            wanted.as_deref().is_some_and(|w| {
                label.eq_ignore_ascii_case(w) || label.replace(' ', "-").eq_ignore_ascii_case(w)
            })
        })
        .map_or(Page::Home, |(page, _, _)| *page)
}

/// A sidebar entry: icon and label left-aligned, tinted when selected or hovered.
fn nav_item(ui: &mut egui::Ui, icon: &str, label: &str, selected: bool) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
    let fill = if selected {
        theme::ACCENT.gamma_multiply(0.16)
    } else if resp.hovered() {
        theme::CARD
    } else {
        egui::Color32::TRANSPARENT
    };
    let color = if selected { theme::ACCENT } else { theme::TEXT };
    let painter = ui.painter();
    painter.rect_filled(rect, 8, fill);
    painter.text(
        rect.left_center() + egui::vec2(12.0, 0.0),
        egui::Align2::LEFT_CENTER,
        icon,
        egui::FontId::proportional(18.0),
        color,
    );
    painter.text(
        rect.left_center() + egui::vec2(42.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(
            15.0,
            if selected {
                theme::semibold()
            } else {
                egui::FontFamily::Proportional
            },
        ),
        color,
    );
    resp.clicked()
}
