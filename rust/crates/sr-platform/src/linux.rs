use crate::apply::{self, Coalescer, SystemIp};
use crate::counters;
use sr_linux::model::{Interface, RoutePlan};
use sr_linux::{discovery, route_cmd};

use crate::Platform;

pub struct Linux;

impl Platform for Linux {
    fn name(&self) -> &'static str {
        "linux"
    }

    fn interfaces(&self) -> Result<Vec<Interface>, String> {
        Ok(discovery::snapshot())
    }

    fn counters(&self, link: &str) -> Option<(u64, u64)> {
        counters::read(link, 0)
    }

    fn interface_index(&self, link: &str) -> Option<u32> {
        std::fs::read_to_string(format!("/sys/class/net/{link}/ifindex"))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    fn can_route(&self) -> bool {
        true
    }

    fn apply(&self, plan: &RoutePlan) -> Result<(), String> {
        let commands = route_cmd::commands(plan);
        let mut result = Ok(());
        Coalescer::system()
            .run(|| result = apply::apply(&SystemIp, &commands))
            .map_err(|e| e.to_string())?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_has_an_index_and_counters() {
        assert_eq!(Linux.interface_index("lo"), Some(1));
        assert!(Linux.counters("lo").is_some());
        assert!(Linux.can_route());
    }
}
