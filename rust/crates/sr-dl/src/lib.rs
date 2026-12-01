//! Fetch one big file over several links at once (plexo's idea, pinned to links like net-merge).
//! Planning lives in `sr_core::download`; this crate does the I/O.

pub mod fetch;
pub mod run;
pub mod speedtest;
