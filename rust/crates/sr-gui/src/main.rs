mod app;
mod backend;
mod events;
mod icons;
mod jobs;
mod logo;
mod model;
mod notify;
mod pages;
mod proxy_view;
mod speed_view;
mod store;
mod theme;
mod view;
mod watch;
mod widgets;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let demo = args.iter().any(|a| a == "--demo");
    let light = args.iter().any(|a| a == "--light");
    let screenshot = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    // `--size 760x560` opens the window at that size (for screenshots of narrow layouts).
    let size = args
        .iter()
        .position(|a| a == "--size")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.split_once('x'))
        .and_then(|(w, h)| Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?]))
        .unwrap_or([1180.0, 820.0]);
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Smart Routing")
        .with_app_id("smart-routing")
        .with_inner_size(size)
        .with_min_inner_size([720.0, 520.0]);
    let viewport = match logo::window_icon() {
        Some(icon) => viewport.with_icon(icon),
        None => viewport,
    };
    eframe::run_native(
        "Smart Routing",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(app::App::new(demo, screenshot.clone(), light)))
        }),
    )
}
