//! Runtime half of Smart Routing. Side effects (sockets, `ip`, lock files) sit behind small
//! adapters so [`engine::Engine`] can be tested with fakes.

pub mod engine;
pub mod events;
pub mod probe;
pub mod service;
