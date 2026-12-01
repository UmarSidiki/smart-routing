//! Pure decision logic for Smart Routing. No sockets, no threads, no wall clock:
//! time and randomness are injected so every rule can be unit tested offline.

pub mod allowance;
pub mod clock;
pub mod download;
pub mod family;
pub mod limits;
pub mod rng;
pub mod scheduler;
