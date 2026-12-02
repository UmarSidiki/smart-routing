//! Small reusable pieces: cards, pills, status dots, sparklines.

use eframe::egui::{self, Color32, Response, RichText, Sense, Stroke, Ui};

use crate::theme;
use crate::view::Tone;

pub fn tone_color(t: Tone) -> Color32 {
    match t {
        Tone::Good => theme::good(),
        Tone::Warn => theme::warn(),
        Tone::Bad => theme::bad(),
    }
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_with(ui, theme::card(), theme::border(), add)
}

/// A card tinted by a status color, for the one card that sums everything up.
pub fn tinted_card<R>(ui: &mut Ui, tint: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_with(
        ui,
        theme::card().lerp_to_gamma(tint, 0.10),
        tint.gamma_multiply(0.5),
        add,
    )
}

fn card_with<R>(ui: &mut Ui, fill: Color32, border: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let shadow = egui::epaint::Shadow {
        offset: [0, 2],
        blur: 10,
        spread: 0,
        color: if theme::is_dark() {
            egui::Color32::from_black_alpha(70)
        } else {
            egui::Color32::from_black_alpha(18)
        },
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(14)
        .shadow(shadow)
        .inner_margin(16)
        .show(ui, |ui| {
            // Frame margins (2 × 16) and stroke (2 × 1) sit outside the content width.
            ui.set_width((ui.available_width() - 34.0).max(0.0));
            add(ui)
        })
        .inner
}

pub fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}

/// A small rounded label, e.g. PHONE or COOLING.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .corner_radius(20)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(color));
        });
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).color(theme::muted()));
}

pub fn big_number(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).small().color(theme::muted()));
        ui.label(
            RichText::new(value)
                .font(egui::FontId::new(19.0, theme::semibold()))
                .color(color),
        );
    });
}

pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).strong().color(theme::on_accent())).fill(theme::accent())
}

/// Status as icon + word in the tone's color, so color is never the only signal.
pub fn status_badge(ui: &mut Ui, tone: Option<Tone>, text: &str) {
    let (icon, color) = match tone {
        Some(Tone::Good) => (icons::CHECK_CIRCLE, theme::good()),
        Some(Tone::Warn) => (icons::WARNING, theme::warn()),
        Some(Tone::Bad) => (icons::X_CIRCLE, theme::bad()),
        None => (icons::WIFI_SLASH, theme::muted()),
    };
    ui.label(RichText::new(format!("{icon}  {text}")).color(color));
}

/// iOS-style switch; returns the response with `changed()` set on a flip.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(egui::vec2(40.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let track = theme::border().lerp_to_gamma(theme::accent(), t);
    let painter = ui.painter();
    painter.rect_filled(rect, 11, track);
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    painter.circle_filled(egui::pos2(x, rect.center().y), 8.0, Color32::WHITE);
    resp
}

/// A setting row: switch on the left, label and help text beside it.
pub fn setting_row(ui: &mut Ui, on: &mut bool, label: &str, help: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        changed = toggle(ui, on).changed();
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(label).font(egui::FontId::new(13.5, theme::semibold())));
            ui.label(RichText::new(help).small().color(theme::muted()));
        });
    });
    changed
}

/// Pick one of a few options, shown side by side. Returns true when the choice changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(theme::bg())
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(8)
        .inner_margin(2)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (v, label) in options {
                    let selected = *value == *v;
                    let text = RichText::new(*label).color(if selected {
                        theme::on_accent()
                    } else {
                        theme::text()
                    });
                    let button = egui::Button::new(text)
                        .fill(if selected {
                            theme::accent()
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(Stroke::NONE)
                        .min_size(egui::vec2(40.0, 26.0));
                    if ui.add(button).clicked() && !selected {
                        *value = *v;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// One line of a chart: what it is called, its samples and its fixed color.
pub struct Line<'a> {
    pub label: &'a str,
    pub values: &'a [f32],
    pub color: Color32,
}

fn fill_under(painter: &egui::Painter, pts: &[egui::Pos2], bottom: f32, color: Color32) {
    let mut mesh = egui::Mesh::default();
    let top = color.gamma_multiply(0.28);
    let base = color.gamma_multiply(0.0);
    for (i, p) in pts.iter().enumerate() {
        mesh.colored_vertex(*p, top);
        mesh.colored_vertex(egui::pos2(p.x, bottom), base);
        if i > 0 {
            let k = (i * 2) as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Line chart on one scale, newest on the right: soft grid, filled first line,
/// a readout under the pointer and a legend (always shown for two or more lines).
pub fn chart(ui: &mut Ui, height: f32, lines: &[Line<'_>]) {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8, theme::bg());
    let max = lines
        .iter()
        .flat_map(|l| l.values.iter().copied())
        .fold(1.0_f32, f32::max)
        * 1.1;
    let plot = rect.shrink2(egui::vec2(8.0, 10.0));
    for frac in [0.25, 0.5, 0.75] {
        let y = plot.bottom() - plot.height() * frac;
        painter.hline(
            plot.x_range(),
            y,
            Stroke::new(1.0, theme::border().gamma_multiply(0.5)),
        );
    }
    let point = |i: usize, n: usize, v: f32| {
        egui::pos2(
            plot.left() + plot.width() * i as f32 / (n.max(2) - 1) as f32,
            plot.bottom() - plot.height() * (v / max),
        )
    };
    for (n, line) in lines.iter().enumerate() {
        if line.values.len() < 2 {
            continue;
        }
        let pts: Vec<_> = line
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| point(i, line.values.len(), *v))
            .collect();
        if n == 0 {
            fill_under(&painter, &pts, plot.bottom(), line.color);
        }
        painter.add(egui::Shape::line(pts, Stroke::new(2.0, line.color)));
    }
    painter.text(
        rect.left_top() + egui::vec2(10.0, 4.0),
        egui::Align2::LEFT_TOP,
        format!("{:.0} Mbit/s", max / 1.1),
        egui::FontId::proportional(11.0),
        theme::muted(),
    );
    if let (Some(pos), Some(first)) = (resp.hover_pos(), lines.first()) {
        let n = first.values.len();
        if n >= 2 {
            let i = (((pos.x - plot.left()) / plot.width()) * (n - 1) as f32)
                .round()
                .clamp(0.0, (n - 1) as f32) as usize;
            let x = point(i, n, 0.0).x;
            painter.vline(x, plot.y_range(), Stroke::new(1.0, theme::muted()));
            let readout: Vec<String> = lines
                .iter()
                .filter_map(|l| {
                    l.values
                        .get(i)
                        .map(|v| format!("{}  {v:.1} Mbit/s", l.label))
                })
                .collect();
            resp.on_hover_text(readout.join("\n"));
        }
    }
    if lines.len() >= 2 {
        ui.horizontal(|ui| {
            for l in lines {
                dot(ui, l.color);
                ui.label(RichText::new(l.label).small().color(theme::muted()));
                ui.add_space(8.0);
            }
        });
    }
}

use crate::icons;
