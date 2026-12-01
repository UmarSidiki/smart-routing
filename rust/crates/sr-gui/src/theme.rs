//! Carbon (dark) and paper (light) palettes, spacing and type sizes: colors, spacing and type sizes.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

static DARK: AtomicBool = AtomicBool::new(true);

pub fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Carbon with paper-white text, or warm paper with ink text.
fn pick(dark: u32, light: u32) -> Color32 {
    rgb(if is_dark() { dark } else { light })
}

pub fn bg() -> Color32 {
    pick(0x131314, 0xF7F4EC)
}
pub fn sidebar() -> Color32 {
    pick(0x19191B, 0xEFEBE0)
}
pub fn card() -> Color32 {
    pick(0x1E1E20, 0xFDFCF8)
}
pub fn border() -> Color32 {
    pick(0x323235, 0xDDD8CA)
}
pub fn text() -> Color32 {
    pick(0xF3F0E8, 0x1E1C18)
}
pub fn muted() -> Color32 {
    pick(0x9B978D, 0x6A665C)
}
pub fn accent() -> Color32 {
    pick(0x7FA9F2, 0x2A66D0)
}
/// Text and icons drawn on an accent-filled button.
pub fn on_accent() -> Color32 {
    pick(0x10151F, 0xFFFFFF)
}
pub fn good() -> Color32 {
    pick(0x63C08F, 0x12603A)
}
pub fn warn() -> Color32 {
    pick(0xE3B259, 0x8A5306)
}
pub fn bad() -> Color32 {
    pick(0xEA7872, 0xB02E27)
}

/// One of the eight named connection colours, with a value for each appearance.
pub fn swatch(name: &str) -> Color32 {
    match name {
        "teal" => pick(0x5FD3C4, 0x0E7C6B),
        "amber" => pick(0xE8B961, 0xA86A0F),
        "steel" => pick(0x9DB2C9, 0x4A6076),
        "violet" => pick(0xB99BF2, 0x6A3FB8),
        "rose" => pick(0xEE8FA9, 0xB33A5D),
        "lime" => pick(0xA9D36B, 0x557A17),
        "sky" => pick(0x77BDF0, 0x1E6FA8),
        "slate" => pick(0x9A9AA6, 0x555563),
        _ => muted(),
    }
}

/// Family for headings and key numbers.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let faces: [(&str, &[u8]); 3] = [
        ("inter", include_bytes!("../assets/Inter-Regular.ttf")),
        (
            "inter-semibold",
            include_bytes!("../assets/Inter-SemiBold.ttf"),
        ),
        ("phosphor", include_bytes!("../assets/Phosphor.ttf")),
    ];
    for (name, bytes) in faces {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "inter".into());
    // Icons live in the private-use area, so the font works as a fallback in every text.
    proportional.push("phosphor".into());
    fonts.families.insert(
        semibold(),
        vec!["inter-semibold".into(), "inter".into(), "phosphor".into()],
    );
    ctx.set_fonts(fonts);
}

/// Install fonts once; colors are applied by `apply_colors` whenever the mode changes.
pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(egui::ThemePreference::System);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.text_styles = [
            (TextStyle::Heading, FontId::new(22.0, semibold())),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
    });
}

pub fn apply_colors(ctx: &egui::Context) {
    let dark = is_dark();
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = bg();
    v.window_fill = card();
    v.extreme_bg_color = if dark { rgb(0x0E0E0F) } else { rgb(0xFFFFFF) };
    v.override_text_color = Some(text());
    v.selection.bg_fill = accent().gamma_multiply(0.35);
    v.hyperlink_color = accent();
    let round = egui::CornerRadius::same(7);
    let (rest, hover) = if dark {
        (rgb(0x2A2A2D), rgb(0x38383C))
    } else {
        (rgb(0xEAE5D8), rgb(0xE0DACA))
    };
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = round;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border());
    v.widgets.inactive.bg_fill = rest;
    v.widgets.inactive.weak_bg_fill = rest;
    v.widgets.hovered.weak_bg_fill = hover;
    v.widgets.hovered.bg_fill = hover;
    ctx.set_visuals(v);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(c: u8) -> f64 {
        let s = c as f64 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(c: Color32) -> f64 {
        0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn text_and_status_colours_pass_wcag_aa_in_both_themes() {
        for dark in [false, true] {
            set_dark(dark);
            for background in [bg(), card(), sidebar()] {
                for (label, colour) in [
                    ("text", text()),
                    ("muted", muted()),
                    ("good", good()),
                    ("warn", warn()),
                    ("bad", bad()),
                    ("accent", accent()),
                ] {
                    let ratio = contrast(colour, background);
                    assert!(
                        ratio >= 4.5,
                        "{label} on a background has contrast {ratio:.2} (dark={dark})"
                    );
                }
            }
        }
        set_dark(true);
    }
}
