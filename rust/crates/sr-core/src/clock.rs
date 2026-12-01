use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Monotonic seconds since an arbitrary start.
pub trait Clock: Send + Sync {
    fn now(&self) -> f64;
}

/// Real monotonic clock.
pub struct SystemClock(Instant);

impl SystemClock {
    pub fn new() -> Self {
        Self(Instant::now())
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }
}

/// Hand-driven clock for tests; clones share the same time.
#[derive(Clone, Default)]
pub struct ManualClock(Arc<Mutex<f64>>);

impl ManualClock {
    pub fn advance(&self, secs: f64) {
        *self.0.lock().expect("clock lock") += secs;
    }
}

impl Clock for ManualClock {
    fn now(&self) -> f64 {
        *self.0.lock().expect("clock lock")
    }
}
