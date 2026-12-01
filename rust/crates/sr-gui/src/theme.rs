//! One dark theme for the whole app: colors, spacing and type sizes.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(14, 17, 23);
pub const SIDEBAR: Color32 = Color32::from_rgb(19, 23, 31);
pub const CARD: Color32 = Color32::from_rgb(25, 30, 40);
pub const BORDER: Color32 = Color32::from_rgb(42, 49, 63);
pub const TEXT: Color32 = Color32::from_rgb(230, 235, 245);
pub const MUTED: Color32 = Color32::from_rgb(138, 148, 166);
pub const ACCENT: Color32 = Color32::from_rgb(86, 156, 255);
pub const GOOD: Color32 = Color32::from_rgb(70, 190, 125);
pub const WARN: Color32 = Color32::from_rgb(240, 182, 62);
pub const BAD: Color32 = Color32::from_rgb(240, 96, 96);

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

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(11, 13, 18);
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    v.hyperlink_color = ACCENT;
    let round = egui::CornerRadius::same(8);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = round;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.bg_fill = Color32::from_rgb(36, 43, 56);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(36, 43, 56);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(48, 58, 76);
    v.widgets.hovered.bg_fill = Color32::from_rgb(48, 58, 76);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(10.0, 10.0);
        s.spacing.button_padding = egui::vec2(14.0, 8.0);
        s.spacing.interact_size.y = 30.0;
        s.text_styles = [
            (TextStyle::Heading, FontId::new(26.0, semibold())),
            (TextStyle::Body, FontId::proportional(15.0)),
            (TextStyle::Button, FontId::proportional(15.0)),
            (TextStyle::Small, FontId::proportional(12.5)),
            (TextStyle::Monospace, FontId::monospace(14.0)),
        ]
        .into();
    });
}
