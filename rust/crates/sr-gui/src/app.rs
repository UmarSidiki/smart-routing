use std::time::Duration;

use eframe::egui::{self, RichText};
use sr_config::{Appearance, SharingMode};

use crate::icons;
use crate::model::Model;
use crate::pages::{activity, apps, health, home, proxy, settings, speed};
use crate::theme;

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

/// Below this window width the sidebar shows icons only.
const COMPACT_BELOW: f32 = 980.0;
/// Pages never grow wider than this, so a wide window keeps lines readable.
const CONTENT_MAX: f32 = 1120.0;

pub struct App {
    demo: bool,
    screenshot: Option<std::path::PathBuf>,
    shot_frames: u32,
    requested_shot: bool,
    model: Option<Model>,
    light: bool,
    page: Page,
    home: home::State,
    proxy: proxy::State,
    apps: apps::State,
    health: health::State,
    activity: activity::State,
    themed: bool,
    logo: Option<egui::TextureHandle>,
}

/// What the sidebar says about sharing, as icon, colour and words.
struct Status {
    icon: &'static str,
    color: egui::Color32,
    text: String,
    proxy: Option<String>,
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
            home: home::State::default(),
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
            logo: None,
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, compact: bool, status: &Status) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
            if self.logo.is_none() {
                self.logo = crate::logo::texture(ui.ctx());
            }
            if let Some(logo) = &self.logo {
                ui.painter().image(
                    logo.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
            if !compact {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(
                        RichText::new("Smart Routing")
                            .font(egui::FontId::new(16.5, theme::semibold())),
                    );
                    ui.label(
                        RichText::new("All your internet, at once")
                            .size(11.5)
                            .color(theme::muted()),
                    );
                });
            }
        });
        ui.add_space(18.0);
        for (page, icon, label) in NAV {
            if nav_item(ui, icon, label, self.page == page, compact) {
                self.page = page;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(6.0);
            if !compact {
                ui.label(
                    RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                        .size(11.5)
                        .color(theme::muted()),
                );
            }
            let proxy_text = match &status.proxy {
                Some(addr) => format!("Local proxy on {addr}"),
                None => "Local proxy off".to_owned(),
            };
            let proxy_color = if status.proxy.is_some() {
                theme::good()
            } else {
                theme::muted()
            };
            footer_line(
                ui,
                icons::GLOBE_HEMISPHERE_WEST,
                proxy_color,
                &proxy_text,
                compact,
            );
            if footer_line(ui, status.icon, status.color, &status.text, compact).clicked() {
                self.page = Page::Home;
            }
            ui.add_space(2.0);
        });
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

fn status_of(model: &Model) -> Status {
    let snap = model.snapshot.as_ref();
    let service = snap.is_some_and(|s| s.service);
    let online = snap.is_some_and(|s| s.online);
    let proxy = model
        .backend
        .proxy_listen()
        .map(str::to_owned)
        .or_else(|| snap.and_then(|s| s.proxy_listen.clone()));
    let (icon, color, text) = if model.is_demo() || service {
        match model.mode() {
            SharingMode::Off => (icons::WIFI_SLASH, theme::muted(), "Sharing is off".into()),
            SharingMode::Route if online => {
                (icons::CHECK_CIRCLE, theme::good(), "Route mode on".into())
            }
            SharingMode::Vpn if online => {
                (icons::CHECK_CIRCLE, theme::good(), "VPN mode on".into())
            }
            _ => {
                let working = snap
                    .map(|s| crate::view::working(&s.stats))
                    .unwrap_or_default();
                match working.as_slice() {
                    [] => (
                        icons::WARNING,
                        theme::warn(),
                        "No connection has internet".into(),
                    ),
                    [one] => (
                        icons::CHECK_CIRCLE,
                        theme::good(),
                        format!("Using {}", crate::view::label(one)),
                    ),
                    _ => (icons::WARNING, theme::warn(), "Starting to share".into()),
                }
            }
        }
    } else {
        (
            icons::WARNING,
            theme::warn(),
            "Background service off".into(),
        )
    };
    Status {
        icon,
        color,
        text,
        proxy,
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.sync_theme(&ctx);
        let (demo, light) = (self.demo, self.light);
        let model = self.model.get_or_insert_with(|| {
            let mut model = Model::new(ctx.clone(), demo);
            if light {
                model.store.config.appearance = Appearance::Light;
            }
            model
        });
        model.refresh();
        let status = status_of(model);
        let compact = ctx.content_rect().width() < COMPACT_BELOW;
        egui::Panel::left("nav")
            .exact_size(if compact { 70.0 } else { 220.0 })
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::sidebar())
                    .inner_margin(egui::Margin::symmetric(if compact { 10 } else { 14 }, 14)),
            )
            .show(ui, |ui| self.sidebar(ui, compact, &status));
        let model = self.model.as_mut().expect("created above");
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin::symmetric(24, 20)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let avail = ui.available_width();
                        let width = avail.min(CONTENT_MAX);
                        let pad = ((avail - width) / 2.0).floor();
                        ui.horizontal_top(|ui| {
                            ui.add_space(pad);
                            ui.vertical(|ui| {
                                ui.set_width(width);
                                crate::pages::banner::service(ui, model);
                                match self.page {
                                    Page::Home => home::show(ui, model, &mut self.home),
                                    Page::Apps => apps::show(ui, model, &mut self.apps),
                                    Page::Proxy => proxy::show(ui, model, &mut self.proxy),
                                    Page::Speed => speed::show(ui, model),
                                    Page::Health => health::show(ui, model, &mut self.health),
                                    Page::Activity => activity::show(ui, model, &mut self.activity),
                                    Page::Settings => settings::show(ui, model),
                                }
                            });
                        });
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

/// A sidebar entry: icon and label, tinted when selected or hovered. Compact shows the icon
/// alone, with the label as a tooltip.
fn nav_item(ui: &mut egui::Ui, icon: &str, label: &str, selected: bool, compact: bool) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::click());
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
    if compact {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(20.0),
            color,
        );
    } else {
        painter.text(
            rect.left_center() + egui::vec2(14.0, 0.0),
            egui::Align2::LEFT_CENTER,
            icon,
            egui::FontId::proportional(19.0),
            color,
        );
        // One font for every state: a bolder selected label would shift as the selection moves.
        painter.text(
            rect.left_center() + egui::vec2(46.0, 0.0),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::new(14.0, theme::semibold()),
            color,
        );
    }
    let resp = if compact {
        resp.on_hover_text(label)
    } else {
        resp
    };
    resp.clicked()
}

/// A status line at the foot of the sidebar: icon and words, or the icon with a tooltip.
fn footer_line(
    ui: &mut egui::Ui,
    icon: &str,
    color: egui::Color32,
    text: &str,
    compact: bool,
) -> egui::Response {
    if compact {
        ui.add(
            egui::Label::new(RichText::new(icon).size(17.0).color(color))
                .sense(egui::Sense::click()),
        )
        .on_hover_text(text)
    } else {
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon).size(14.0).color(color));
            ui.add(
                egui::Label::new(RichText::new(text).size(12.5).color(color))
                    .sense(egui::Sense::click()),
            )
        })
        .inner
    }
}
