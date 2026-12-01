use std::time::Duration;

use eframe::egui::{self, RichText};

use crate::icons;
use crate::model::Model;
use crate::pages::{activity, apps, health, home, proxy, settings, speed};
use crate::theme;
use crate::widgets::dot;
use sr_config::Appearance;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Apps,
    Proxy,
    Speed,
    Health,
    Activity,
    Settings,
}

const NAV: [(Page, &str, &str); 7] = [
    (Page::Home, icons::HOUSE, "Home"),
    (Page::Apps, icons::APP_WINDOW, "Apps"),
    (Page::Proxy, icons::GLOBE_HEMISPHERE_WEST, "Proxy"),
    (Page::Speed, icons::GAUGE, "Speed test"),
    (Page::Health, icons::HEARTBEAT, "Health"),
    (Page::Activity, icons::LIST_BULLETS, "Activity"),
    (Page::Settings, icons::GEAR, "Settings"),
];

pub struct App {
    demo: bool,
    screenshot: Option<std::path::PathBuf>,
    shot_frames: u32,
    requested_shot: bool,
    model: Option<Model>,
    light: bool,
    page: Page,
    proxy: proxy::State,
    apps: apps::State,
    health: health::State,
    activity: activity::State,
    themed: bool,
}

impl App {
    pub fn new(demo: bool, screenshot: Option<std::path::PathBuf>, light: bool) -> Self {
        Self {
            demo,
            screenshot,
            shot_frames: 0,
            requested_shot: false,
            model: None,
            page: start_page(),
            proxy: proxy::State::default(),
            apps: apps::State::default(),
            health: if demo {
                health::State::demo()
            } else {
                health::State::default()
            },
            activity: activity::State::default(),
            light,
            themed: false,
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, proxy_on: bool) {
        ui.add_space(8.0);
        ui.label(RichText::new("Smart Routing").font(egui::FontId::new(17.0, theme::semibold())));
        ui.label(
            RichText::new("All your internet, at once")
                .small()
                .color(theme::muted()),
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
                    .color(theme::muted()),
            );
            ui.horizontal(|ui| {
                dot(
                    ui,
                    if proxy_on {
                        theme::good()
                    } else {
                        theme::muted()
                    },
                );
                ui.label(
                    RichText::new(if proxy_on {
                        "Proxy running"
                    } else {
                        "Proxy stopped"
                    })
                    .small()
                    .color(theme::muted()),
                );
            });
        });
    }
}

impl App {
    /// Follow the chosen appearance (or the desktop) and repaint colors when it flips.
    fn sync_theme(&mut self, ctx: &egui::Context) {
        let wanted = self
            .model
            .as_ref()
            .map_or(Appearance::Auto, |m| m.store.config.appearance);
        ctx.set_theme(match wanted {
            Appearance::Auto => egui::ThemePreference::System,
            Appearance::Light => egui::ThemePreference::Light,
            Appearance::Dark => egui::ThemePreference::Dark,
        });
        let dark = ctx.theme() == egui::Theme::Dark;
        if dark != theme::is_dark() || !self.themed {
            theme::set_dark(dark);
            theme::apply_colors(ctx);
            self.themed = true;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.sync_theme(&ctx);
        let demo = self.demo;
        let light = self.light;
        let model = self.model.get_or_insert_with(|| {
            let mut model = Model::new(ctx.clone(), demo);
            if light {
                model.store.config.appearance = sr_config::Appearance::Light;
            }
            model
        });
        model.refresh();
        let proxy_on = model.backend.proxy_listen().is_some()
            || model
                .snapshot
                .as_ref()
                .and_then(|s| s.proxy_listen.as_ref())
                .is_some();
        egui::Panel::left("nav")
            .exact_size(184.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::sidebar()).inner_margin(12))
            .show(ui, |ui| self.sidebar(ui, proxy_on));
        let model = self.model.as_mut().expect("created above");
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::bg()).inner_margin(18))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| match self.page {
                        Page::Home => home::show(ui, model),
                        Page::Apps => apps::show(ui, model, &mut self.apps),
                        Page::Proxy => proxy::show(ui, model, &mut self.proxy),
                        Page::Speed => speed::show(ui, model),
                        Page::Health => health::show(ui, model, &mut self.health),
                        Page::Activity => activity::show(ui, model, &mut self.activity),
                        Page::Settings => settings::show(ui, model),
                    });
            });
        if self.screenshot.is_some() {
            self.capture(&ctx);
        }
        // Rates are redrawn from fresh snapshots; this keeps animations and counters moving.
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    /// Ask egui for one frame after the layout settles, save it, and close.
    fn capture(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else {
            return;
        };
        self.shot_frames += 1;
        if !self.requested_shot && self.shot_frames >= 3 {
            let repaint = ctx.clone();
            let path = path.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |image| {
                    if let Err(e) = image::save_buffer(
                        &path,
                        image.as_raw(),
                        image.width() as u32,
                        image.height() as u32,
                        image::ColorType::Rgba8,
                    ) {
                        eprintln!("cannot save {}: {e}", path.display());
                    }
                    repaint.send_viewport_cmd(egui::ViewportCommand::Close);
                }),
            ));
            self.requested_shot = true;
        }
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
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
    let fill = if selected {
        theme::accent().gamma_multiply(0.16)
    } else if resp.hovered() {
        theme::card()
    } else {
        egui::Color32::TRANSPARENT
    };
    let color = if selected {
        theme::accent()
    } else {
        theme::text()
    };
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
            13.5,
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
