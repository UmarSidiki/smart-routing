//! Turn one engine round into the snapshot every front end reads.

use sr_api::{AllowanceView, LinkSnapshot, Snapshot};
use sr_config::{Config, SharingMode};
use sr_core::allowance::{self, period_key, Usage};
use sr_core::scheduler::SlotStats;

use crate::engine::Round;

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn build(
    round: &Round,
    stats: &[SlotStats],
    config: &Config,
    usage: &mut Usage,
    proxy_listen: Option<String>,
    service: bool,
    error: Option<String>,
) -> Snapshot {
    let now = unix_now();
    let mut links = Vec::with_capacity(stats.len());
    for s in stats {
        let network = round.identity.key(&s.name);
        let settings = config.link_for(network.as_deref(), &s.name);
        let allowance = settings.and_then(|l| {
            (l.allowance_gb > 0.0).then(|| {
                let key = network.clone().unwrap_or_else(|| s.name.clone());
                let period = period_key(now, l.period);
                let used = usage.used(&key, &period);
                AllowanceView {
                    gb: l.allowance_gb,
                    period: l.period,
                    used,
                    fraction: allowance::fraction(used, l.allowance_gb),
                    blocked: allowance::level(used, l.allowance_gb) == allowance::Level::Used,
                }
            })
        });
        let mut link = LinkSnapshot::from(s);
        link.network = network;
        link.display_name = settings.and_then(|l| l.name.clone());
        link.color = settings.and_then(|l| l.color.clone());
        link.allowance = allowance;
        if let Some(i) = round.interfaces.iter().find(|i| i.name == s.name) {
            link.product = i.product.clone();
            link.wireless = i.wireless;
        }
        links.push(link);
    }
    Snapshot {
        service,
        version: env!("CARGO_PKG_VERSION").into(),
        mode: config.mode,
        online: config.mode == SharingMode::Route && round.plan.uplinks.len() >= 2,
        proxy_listen,
        stats: links,
        interfaces: round.interfaces.clone(),
        plan: round.plan.clone(),
        error,
        proxies: round.proxy_status.clone(),
    }
}

/// The version file the Health page compares against its own version.
pub fn write_version(root: &std::path::Path) -> std::io::Result<()> {
    let dir = root.join("run/smart-routing");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("version"), env!("CARGO_PKG_VERSION"))
}
