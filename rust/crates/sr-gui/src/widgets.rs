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
            // The frame has already taken its margins off, so the content fills what is left.
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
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

/// Every button has this height, so a row of buttons and fields lines up and never jumps.
pub const BUTTON_HEIGHT: f32 = 32.0;

pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).strong().color(theme::on_accent()))
        .fill(theme::accent())
        .min_size(egui::vec2(0.0, BUTTON_HEIGHT))
}

pub fn secondary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text)).min_size(egui::vec2(0.0, BUTTON_HEIGHT))
}

/// For actions that remove something: the word says so, the colour only helps.
pub fn danger_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).color(theme::bad()))
        .min_size(egui::vec2(0.0, BUTTON_HEIGHT))
}

/// A card with a title (and an optional line under it) before its content.
pub fn section<R>(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    card(ui, |ui| {
        ui.label(RichText::new(title).font(egui::FontId::new(15.5, theme::semibold())));
        if let Some(sub) = subtitle {
            ui.label(RichText::new(sub).color(theme::muted()));
        }
        ui.add_space(4.0);
        add(ui)
    })
}

/// How many columns at least `min_width` wide fit in the space left (between 1 and `max`).
pub fn columns_for(ui: &Ui, min_width: f32, max: usize) -> usize {
    let gap = ui.spacing().item_spacing.x;
    let fit = ((ui.available_width() + gap) / (min_width + gap)).floor() as usize;
    fit.clamp(1, max.max(1))
}

/// Lay items out in rows of equal columns that follow the window: one column in a narrow
/// window, more as it grows.
pub fn grid<T>(
    ui: &mut Ui,
    items: &[T],
    min_width: f32,
    max_cols: usize,
    mut show: impl FnMut(&mut Ui, &T),
) {
    let cols = columns_for(ui, min_width, max_cols);
    let gap = ui.spacing().item_spacing.x;
    let width = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    for row in items.chunks(cols) {
        ui.horizontal_top(|ui| {
            for item in row {
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(width);
                        show(ui, item);
                    },
                );
            }
        });
    }
}

/// A rounded square with an app's initials, coloured from its name, for apps without an icon.
pub fn avatar(ui: &mut Ui, name: &str, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    let hue = name
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    let palette = [
        "teal", "steel", "amber", "violet", "rose", "lime", "sky", "slate",
    ];
    let color = theme::swatch(palette[(hue % palette.len() as u32) as usize]);
    let initials: String = name
        .split(|c: char| c.is_whitespace() || c == '.' || c == '-' || c == '_')
        .filter_map(|w| w.chars().next())
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    let painter = ui.painter();
    painter.rect_filled(rect, size * 0.24, color.gamma_multiply(0.22));
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        if initials.is_empty() { "?" } else { &initials },
        egui::FontId::new(size * 0.4, theme::semibold()),
        color,
    );
    resp
}

/// A search field with a magnifying glass; returns the field's response.
pub fn search_box(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(icons::MAGNIFYING_GLASS)
                .size(16.0)
                .color(theme::muted()),
        );
        ui.add(
            egui::TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(ui.available_width())
                .min_size(egui::vec2(0.0, BUTTON_HEIGHT - 4.0)),
        )
    })
    .inner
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
    chart_slots(ui, height, lines, 0);
}

/// `chart` with room for `slots` values across, so lines grow from the left as values arrive
/// (0: as many as the longest line).
pub fn chart_slots(ui: &mut Ui, height: f32, lines: &[Line<'_>], slots: usize) {
    let longest = lines.iter().map(|l| l.values.len()).max().unwrap_or(0);
    let slots = slots.max(longest);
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
            .map(|(i, v)| point(i, slots, *v))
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
    if let Some(pos) = resp.hover_pos() {
        let n = slots;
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
