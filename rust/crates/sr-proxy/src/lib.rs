//! Local SOCKS5 proxy. Point a browser or app at it and every new connection leaves through
//! the link the scheduler picks, so parallel connections use all links at once.

pub mod dial;
pub mod discover;
pub mod http;
pub mod server;
pub mod socks5;
pub mod upstream;
