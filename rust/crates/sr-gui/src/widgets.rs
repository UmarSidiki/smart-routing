//! Small reusable pieces: cards, pills, status dots, sparklines.

use eframe::egui::{self, Color32, RichText, Sense, Stroke, Ui};

use crate::theme;
use crate::view::Tone;

pub fn tone_color(t: Tone) -> Color32 {
    match t {
        Tone::Good => theme::GOOD,
        Tone::Warn => theme::WARN,
        Tone::Bad => theme::BAD,
    }
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(12)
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
    ui.label(RichText::new(text.into()).color(theme::MUTED));
}

pub fn big_number(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).small().color(theme::MUTED));
        ui.label(RichText::new(value).size(22.0).strong().color(color));
    });
}

pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).strong().color(Color32::BLACK)).fill(theme::ACCENT)
}

/// Line graph of several series on one scale, newest on the right.
pub fn sparkline(ui: &mut Ui, height: f32, series: &[(&[f32], Color32)]) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6, Color32::from_rgb(18, 22, 30));
    let max = series
        .iter()
        .flat_map(|(v, _)| v.iter().copied())
        .fold(1.0_f32, f32::max);
    for (values, color) in series {
        if values.len() < 2 {
            continue;
        }
        let step = rect.width() / (values.len() - 1) as f32;
        let pts = values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                egui::pos2(
                    rect.left() + step * i as f32,
                    rect.bottom() - 4.0 - (rect.height() - 8.0) * (v / max),
                )
            })
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.8, *color)));
    }
    painter.text(
        rect.left_top() + egui::vec2(6.0, 3.0),
        egui::Align2::LEFT_TOP,
        format!("{max:.0} Mbit/s"),
        egui::FontId::proportional(11.0),
        theme::MUTED,
    );
}
