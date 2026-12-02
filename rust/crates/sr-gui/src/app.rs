use std::time::Duration;

use eframe::egui::{self, RichText};

use crate::icons;
use crate::model::Model;
use crate::pages::{activity, apps, health, home, proxy, settings, speed};
use crate::theme;
use crate::widgets::{dot, segmented};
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

    fn sidebar(
        &mut self,
        ui: &mut egui::Ui,
        mode: sr_config::SharingMode,
        online: bool,
        service: bool,
        proxy: Option<String>,
    ) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 9, theme::accent());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "SR",
                egui::FontId::new(12.0, theme::semibold()),
                theme::on_accent(),
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(
                    RichText::new("Smart Routing").font(egui::FontId::new(16.5, theme::semibold())),
                );
                ui.label(
                    RichText::new("All your internet, at once")
                        .size(11.5)
                        .color(theme::muted()),
                );
            });
        });
        ui.add_space(18.0);
        for (page, icon, label) in NAV {
            if nav_item(ui, icon, label, self.page == page) {
                self.page = page;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("sr {}", env!("CARGO_PKG_VERSION")))
                    .size(11.5)
                    .color(theme::muted()),
            );
            ui.horizontal(|ui| {
                dot(
                    ui,
                    if proxy.is_some() {
                        theme::good()
                    } else {
                        theme::muted()
                    },
                );
                ui.label(
                    RichText::new(match &proxy {
                        Some(addr) => format!("Proxy {addr}"),
                        None => "Proxy stopped".into(),
                    })
                    .size(12.0)
                    .color(theme::muted()),
                );
            });
            let (icon, color, label) = if !service {
                (
                    icons::WARNING,
                    theme::warn(),
                    "Service not running".to_owned(),
                )
            } else {
                match mode {
                    sr_config::SharingMode::Off => {
                        (icons::WIFI_SLASH, theme::muted(), "Sharing off".to_owned())
                    }
                    sr_config::SharingMode::Route => (
                        icons::CHECK_CIRCLE,
                        theme::good(),
                        "Route mode on".to_owned(),
                    ),
                    sr_config::SharingMode::Vpn if online => (
                        icons::CHECK_CIRCLE,
                        theme::good(),
                        "VPN tunnel on".to_owned(),
                    ),
                    sr_config::SharingMode::Vpn => {
                        (icons::WARNING, theme::warn(), "VPN paused".to_owned())
                    }
                }
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).size(14.0).color(color));
                ui.label(RichText::new(label).size(12.0).color(color));
            });
            ui.add_space(2.0);
        });
    }
}

impl App {
    fn change_mode(model: &mut Model, mode: sr_config::SharingMode) {
        match model.backend.set_mode(mode) {
            Ok(()) => {
                model.store.config.mode = mode;
                model.store.save();
            }
            Err(e) => model.store.message = Some(Err(e)),
        }
    }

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
        let (mode, online, service, error, proxy) = {
            let model = self.model.as_ref().expect("created above");
            let mode = model
                .snapshot
                .as_ref()
                .map_or(model.store.config.mode, |s| s.mode);
            let online = model.snapshot.as_ref().is_some_and(|s| s.online);
            let service = model.snapshot.as_ref().is_some_and(|s| s.service);
            let error = model
                .snapshot
                .as_ref()
                .and_then(|s| s.error.as_deref())
                .map(str::to_owned);
            let proxy = model
                .backend
                .proxy_listen()
                .map(str::to_owned)
                .or_else(|| model.snapshot.as_ref().and_then(|s| s.proxy_listen.clone()));
            (mode, online, service, error, proxy)
        };
        let mut wanted = mode;
        egui::Panel::top("topbar")
            .exact_size(60.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::sidebar())
                    .inner_margin(egui::Margin::symmetric(20, 12)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Sharing").size(12.5).color(theme::muted()));
                    segmented(
                        ui,
                        &mut wanted,
                        &[
                            (sr_config::SharingMode::Off, "Off"),
                            (sr_config::SharingMode::Route, "Route"),
                            (sr_config::SharingMode::Vpn, "VPN"),
                        ],
                    );
                    ui.add_space(12.0);
                    let (icon, color, text) = if !service {
                        (
                            icons::WARNING,
                            theme::warn(),
                            "Proxy only · no background service".into(),
                        )
                    } else if let Some(e) = &error {
                        (icons::X_CIRCLE, theme::bad(), e.clone())
                    } else if online {
                        (
                            icons::CHECK_CIRCLE,
                            theme::good(),
                            format!("{} · traffic is shared", mode.label()),
                        )
                    } else if mode == sr_config::SharingMode::Off {
                        (icons::WIFI_SLASH, theme::muted(), "Not sharing".into())
                    } else {
                        (
                            icons::WARNING,
                            theme::warn(),
                            "Waiting for a second connection".into(),
                        )
                    };
                    ui.label(RichText::new(icon).size(14.0).color(color));
                    ui.label(RichText::new(text).size(12.5).color(color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        dot(
                            ui,
                            if proxy.is_some() {
                                theme::good()
                            } else {
                                theme::muted()
                            },
                        );
                        ui.label(
                            RichText::new(match &proxy {
                                Some(addr) => format!("Proxy {addr}"),
                                None => "Proxy stopped".into(),
                            })
                            .size(12.5)
                            .color(theme::muted()),
                        );
                    });
                });
            });
        if wanted != mode {
            if let Some(model) = self.model.as_mut() {
                Self::change_mode(model, wanted);
            }
        }
        egui::Panel::left("nav")
            .exact_size(210.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::sidebar())
                    .inner_margin(egui::Margin::symmetric(14, 12)),
            )
            .show(ui, |ui| {
                self.sidebar(ui, mode, online, service, proxy.clone())
            });
        let model = self.model.as_mut().expect("created above");
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::bg()).inner_margin(22))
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
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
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
    painter.rect_filled(rect, 10, fill);
    painter.text(
        rect.left_center() + egui::vec2(14.0, 0.0),
        egui::Align2::LEFT_CENTER,
        icon,
        egui::FontId::proportional(19.0),
        color,
    );
    painter.text(
        rect.left_center() + egui::vec2(46.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(
            14.0,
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
