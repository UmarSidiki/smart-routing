//! Looks for the background service while the window runs without it.
//!
//! The window can open before the service: at login, or while it restarts after an install or a
//! fix. Until the service answers, the window runs its own engine; once it does, the window
//! switches to it, so the two never edit different settings or fight over the proxy's port.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use eframe::egui;

/// How often to knock. A ping to a missing socket fails at once, so this costs nothing.
const EVERY: Duration = Duration::from_secs(2);

pub struct ServiceWatch {
    found: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl ServiceWatch {
    /// Start looking on a background thread; the window is repainted when the service answers.
    pub fn start(ctx: egui::Context) -> Self {
        let found = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (seen, quit) = (Arc::clone(&found), Arc::clone(&stop));
        thread::spawn(move || {
            while !quit.load(Ordering::Relaxed) {
                thread::sleep(EVERY);
                if sr_api::Client::connect_default().is_some() {
                    seen.store(true, Ordering::Relaxed);
                    ctx.request_repaint();
                    return;
                }
            }
        });
        Self { found, stop }
    }

    /// True once the service has answered.
    pub fn found(&self) -> bool {
        self.found.load(Ordering::Relaxed)
    }
}

impl Drop for ServiceWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
