//! Runtime half of Smart Routing. Side effects (sockets, `ip`, lock files) sit behind small
//! adapters so [`engine::Engine`] can be tested with fakes.

#[cfg(target_os = "linux")]
pub mod apps;
/// The service's control socket; the service itself runs on Linux only.
#[cfg(target_os = "linux")]
pub mod control;
pub mod engine;
pub mod events;
pub mod phones;
pub mod probe;
pub mod service;
pub mod snapshot;
pub mod usage;
