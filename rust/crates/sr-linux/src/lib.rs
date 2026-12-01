//! Linux side of Smart Routing: what links exist, which ones form the multipath default
//! route, and the `ip route` commands that install it. Parsing and planning are pure; only
//! [`discovery::snapshot`] and the CLI shell out.

pub mod discovery;
pub mod identity;
pub mod model;
pub mod plan;
pub mod route_cmd;
pub mod sysctl;
pub mod weights;
