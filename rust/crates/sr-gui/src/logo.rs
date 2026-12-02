//! The app's logo (assets/logo.svg, rendered to logo.png at 256 px) for the window icon and the
//! sidebar.

use eframe::egui;

const PNG: &[u8] = include_bytes!("../assets/logo.png");

fn rgba() -> Option<image::RgbaImage> {
    image::load_from_memory(PNG).ok().map(|i| i.to_rgba8())
}

/// The icon the desktop shows for the window.
pub fn window_icon() -> Option<egui::IconData> {
    let img = rgba()?;
    Some(egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}

/// The logo as a texture, made once and kept by the caller.
pub fn texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = rgba()?;
    let size = [img.width() as usize, img.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("logo", pixels, egui::TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_logo_decodes() {
        let icon = super::window_icon().expect("logo.png decodes");
        assert_eq!((icon.width, icon.height), (256, 256));
    }
}
