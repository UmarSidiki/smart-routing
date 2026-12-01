mod app;
mod backend;
mod model;
mod pages;
mod store;
mod theme;
mod view;
mod widgets;

fn main() -> eframe::Result {
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Smart Routing")
        .with_inner_size([1080.0, 720.0])
        .with_min_inner_size([760.0, 520.0]);
    eframe::run_native(
        "Smart Routing",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(app::App::new()))
        }),
    )
}
