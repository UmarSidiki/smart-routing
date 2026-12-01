mod app;
mod settings;
mod view;

fn main() -> eframe::Result {
    eframe::run_native(
        "Smart Routing",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(app::App::new()))),
    )
}
