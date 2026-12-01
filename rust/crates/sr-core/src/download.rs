//! Download-splitting plan, ported from plexo's planner/scheduler. One big file is cut into
//! blocks that several connections (spread over several links) fetch in parallel, so a single
//! download is faster than any one link. Pure logic: the caller does the HTTP range requests.

pub const MIN_BLOCK: u64 = 1 << 20;
pub const MAX_BLOCK: u64 = 8 << 20;
pub const START_STREAMS_PER_NETWORK: u32 = 8;
pub const MAX_STREAMS_PER_NETWORK: u32 = 32;
pub const MAX_HEDGES_PER_BLOCK: usize = 2;
pub const HEDGE_AFTER_SECS: f64 = 1.5;
pub const MIN_SPLIT_BYTES: u64 = 256 << 10;
pub const BACKOFF_BASE_SECS: f64 = 0.5;
pub const BACKOFF_MAX_SECS: f64 = 30.0;
const TRANSIENT_STATUS: [u16; 6] = [408, 429, 500, 502, 503, 504];

/// Block size: about 64 blocks per network, clamped to 1..8 MiB.
pub fn block_size(total: u64, networks: u32) -> u64 {
    let per = 2 * MAX_STREAMS_PER_NETWORK as u64 * networks.max(1) as u64;
    total.div_ceil(per).clamp(MIN_BLOCK, MAX_BLOCK)
}

/// Streams to run on one network next round: double when every stream received data, up to the ceiling.
pub fn next_stream_target(current: u32, all_received: bool, ceiling: u32) -> u32 {
    let ceiling = ceiling.min(MAX_STREAMS_PER_NETWORK);
    if all_received {
        (current.max(1) * 2).min(ceiling)
    } else {
        current.min(ceiling)
    }
}

/// Which network gets the next stream: the one with the fewest, so each network gets its first
/// stream before any gets a second. Ties go to the lowest index.
pub fn next_network_for_stream(streams: &[u32]) -> Option<usize> {
    streams
        .iter()
        .enumerate()
        .min_by_key(|(i, n)| (**n, *i))
        .map(|(i, _)| i)
}

pub fn is_transient(status: u16) -> bool {
    TRANSIENT_STATUS.contains(&status)
}

/// Seconds to wait before retry number `attempt` (0-based). `jitter` is in `[0,1)`; a server's
/// Retry-After is honoured as a floor.
pub fn backoff(attempt: u32, retry_after: Option<f64>, jitter: f64) -> f64 {
    let exp = (BACKOFF_BASE_SECS * 2f64.powi(attempt.min(16) as i32)).min(BACKOFF_MAX_SECS);
    let wait = exp * (0.5 + 0.5 * jitter);
    retry_after.map_or(wait, |r| wait.max(r))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Holder {
    pub network: usize,
    pub started: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub id: u64,
    pub start: u64,
    pub end: u64,
    pub received: u64,
    pub holders: Vec<Holder>,
}

impl Block {
    pub fn remaining(&self) -> u64 {
        (self.end - self.start).saturating_sub(self.received)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Claim {
    /// Nobody is fetching this block yet.
    Primary { block: u64 },
    /// A second attempt at a slow block held by another network.
    Hedge { block: u64 },
    /// The back half of a block was carved off as `block`; the holder keeps the front.
    Split { block: u64 },
}

pub struct Plan {
    blocks: Vec<Block>,
    next_id: u64,
}

impl Plan {
    pub fn new(total: u64, networks: u32) -> Self {
        let size = block_size(total, networks);
        let mut blocks = Vec::new();
        let mut start = 0;
        while start < total {
            let end = (start + size).min(total);
            blocks.push(Block {
                id: blocks.len() as u64,
                start,
                end,
                received: 0,
                holders: vec![],
            });
            start = end;
        }
        let next_id = blocks.len() as u64;
        Self { blocks, next_id }
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn done(&self) -> bool {
        self.blocks.iter().all(|b| b.remaining() == 0)
    }

    fn block_mut(&mut self, id: u64) -> Option<&mut Block> {
        self.blocks.iter_mut().find(|b| b.id == id)
    }

    /// Hand `network` something to fetch. `rate` is its measured bytes/s, `rate_of` gives the
    /// measured rate of any holder's network (for ETA comparisons).
    pub fn claim(
        &mut self,
        network: usize,
        now: f64,
        rate: f64,
        rate_of: &dyn Fn(usize) -> f64,
    ) -> Option<Claim> {
        if let Some(b) = self
            .blocks
            .iter_mut()
            .find(|b| b.remaining() > 0 && b.holders.is_empty())
        {
            b.holders.push(Holder {
                network,
                started: now,
            });
            return Some(Claim::Primary { block: b.id });
        }
        if let Some(id) = self.hedge_candidate(network, now, rate, rate_of) {
            self.block_mut(id)?.holders.push(Holder {
                network,
                started: now,
            });
            return Some(Claim::Hedge { block: id });
        }
        self.split(network, now)
    }

    fn hedge_candidate(
        &self,
        network: usize,
        now: f64,
        rate: f64,
        rate_of: &dyn Fn(usize) -> f64,
    ) -> Option<u64> {
        if rate <= 0.0 {
            return None;
        }
        self.blocks
            .iter()
            .filter(|b| b.remaining() > 0 && b.holders.len() <= MAX_HEDGES_PER_BLOCK)
            .filter(|b| b.holders.iter().all(|h| h.network != network))
            .filter(|b| {
                b.holders
                    .iter()
                    .map(|h| now - h.started)
                    .fold(0.0, f64::max)
                    >= HEDGE_AFTER_SECS
            })
            .filter(|b| {
                let mine = b.remaining() as f64 / rate;
                let best_theirs = b
                    .holders
                    .iter()
                    .map(|h| b.remaining() as f64 / rate_of(h.network).max(1.0))
                    .fold(f64::INFINITY, f64::min);
                mine < 0.5 * best_theirs
            })
            .max_by_key(|b| b.remaining())
            .map(|b| b.id)
    }

    fn split(&mut self, network: usize, now: f64) -> Option<Claim> {
        let i = self
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                b.remaining() >= 2 * MIN_SPLIT_BYTES
                    && b.holders.iter().all(|h| h.network != network)
            })
            .max_by_key(|(_, b)| b.remaining())?
            .0;
        let id = self.next_id;
        self.next_id += 1;
        let b = &mut self.blocks[i];
        let mid = b.start + b.received + b.remaining() / 2;
        let back = Block {
            id,
            start: mid,
            end: b.end,
            received: 0,
            holders: vec![Holder {
                network,
                started: now,
            }],
        };
        b.end = mid;
        self.blocks.insert(i + 1, back);
        Some(Claim::Split { block: id })
    }

    /// Record that the block is filled up to absolute file offset `offset`. Absolute, not a delta,
    /// so two connections racing on the same block (a hedge) never double-count and leave a hole.
    pub fn advance_to(&mut self, block: u64, offset: u64) {
        if let Some(b) = self.block_mut(block) {
            b.received = b
                .received
                .max(offset.saturating_sub(b.start))
                .min(b.end - b.start);
        }
    }

    /// A plan with one block covering the file, for servers that do not support ranges.
    pub fn single(total: u64) -> Self {
        let blocks = if total == 0 {
            vec![]
        } else {
            vec![Block {
                id: 0,
                start: 0,
                end: total,
                received: 0,
                holders: vec![],
            }]
        };
        Self { blocks, next_id: 1 }
    }

    /// Snapshot of one block, for a fetcher that needs its current range.
    pub fn block(&self, id: u64) -> Option<&Block> {
        self.blocks.iter().find(|b| b.id == id)
    }

    /// A network stopped fetching a block (finished or failed); a failed one becomes claimable again.
    pub fn release(&mut self, block: u64, network: usize) {
        if let Some(b) = self.block_mut(block) {
            b.holders.retain(|h| h.network != network);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    #[test]
    fn block_size_is_clamped() {
        assert_eq!(block_size(10 * MIB, 2), MIN_BLOCK);
        assert_eq!(block_size(100 * 1024 * MIB, 2), MAX_BLOCK);
        assert_eq!(block_size(1000 * MIB, 2), (1000 * MIB).div_ceil(128));
    }

    #[test]
    fn plan_covers_the_file_exactly() {
        let p = Plan::new(10 * MIB + 5, 2);
        assert_eq!(p.blocks().first().unwrap().start, 0);
        assert_eq!(p.blocks().last().unwrap().end, 10 * MIB + 5);
        for w in p.blocks().windows(2) {
            assert_eq!(w[0].end, w[1].start);
        }
    }

    #[test]
    fn streams_double_up_to_ceiling() {
        assert_eq!(next_stream_target(8, true, 32), 16);
        assert_eq!(next_stream_target(16, true, 32), 32);
        assert_eq!(next_stream_target(32, true, 32), 32);
        assert_eq!(next_stream_target(16, true, 20), 20);
        assert_eq!(next_stream_target(8, false, 32), 8);
    }

    #[test]
    fn every_network_gets_a_stream_before_any_gets_two() {
        assert_eq!(next_network_for_stream(&[1, 0, 0]), Some(1));
        assert_eq!(next_network_for_stream(&[1, 1, 0]), Some(2));
        assert_eq!(next_network_for_stream(&[1, 1, 1]), Some(0));
        assert_eq!(next_network_for_stream(&[]), None);
    }

    #[test]
    fn backoff_grows_jitters_and_honours_retry_after() {
        assert!(backoff(0, None, 1.0) <= 0.5 + 1e-9);
        assert!(backoff(3, None, 0.0) >= 2.0 - 1e-9);
        assert!(backoff(20, None, 1.0) <= BACKOFF_MAX_SECS + 1e-9);
        assert_eq!(backoff(0, Some(7.0), 0.5), 7.0);
        assert!(is_transient(503) && is_transient(429) && !is_transient(404));
    }

    #[test]
    fn primary_claims_go_in_order_to_distinct_blocks() {
        let mut p = Plan::new(4 * MIB, 1);
        let a = p.claim(0, 0.0, 1e6, &|_| 1e6);
        let b = p.claim(1, 0.0, 1e6, &|_| 1e6);
        assert_eq!(a, Some(Claim::Primary { block: 0 }));
        assert_eq!(b, Some(Claim::Primary { block: 1 }));
    }

    #[test]
    fn hedge_only_when_slow_and_much_faster() {
        let mut p = Plan::new(MIB, 2);
        p.claim(0, 0.0, 1e5, &|_| 1e5);
        let rates = |n: usize| if n == 0 { 1e5 } else { 1e6 };
        // Too early.
        assert!(!matches!(
            p.clone_claim(1, 0.5, 1e6, &rates),
            Some(Claim::Hedge { .. })
        ));
        // Late and 10x faster: hedge.
        assert_eq!(
            p.claim(1, 2.0, 1e6, &rates),
            Some(Claim::Hedge { block: 0 })
        );
    }

    #[test]
    fn no_hedge_when_requester_is_not_clearly_faster() {
        let mut p = Plan::new(MIB, 2);
        p.claim(0, 0.0, 1e6, &|_| 1e6);
        let got = p.claim(1, 5.0, 1.2e6, &|_| 1e6);
        assert!(!matches!(got, Some(Claim::Hedge { .. })));
    }

    #[test]
    fn split_carves_the_back_half_when_nothing_is_waiting() {
        let mut p = Plan::new(MIB, 1);
        p.claim(0, 0.0, 1e6, &|_| 1e6);
        let got = p.claim(1, 0.0, 1e6, &|_| 1e6);
        assert_eq!(got, Some(Claim::Split { block: 1 }));
        let blocks = p.blocks();
        assert_eq!(blocks[0].end, MIB / 2);
        assert_eq!((blocks[1].start, blocks[1].end), (MIB / 2, MIB));
    }

    #[test]
    fn small_remainders_are_not_split() {
        let mut p = Plan::new(MIN_SPLIT_BYTES, 1);
        p.claim(0, 0.0, 1e6, &|_| 1e6);
        assert_eq!(p.claim(1, 0.0, 1e6, &|_| 1e6), None);
    }

    #[test]
    fn racing_connections_never_double_count() {
        let mut p = Plan::new(MIB, 1);
        p.claim(0, 0.0, 1e6, &|_| 1e6);
        p.advance_to(0, 100);
        p.advance_to(0, 100);
        p.advance_to(0, 50);
        assert_eq!(p.block(0).unwrap().received, 100);
    }

    #[test]
    fn single_block_plan() {
        let p = Plan::single(10);
        assert_eq!((p.blocks().len(), p.blocks()[0].end), (1, 10));
        assert!(Plan::single(0).done());
    }

    #[test]
    fn released_block_is_claimable_again_and_plan_completes() {
        let mut p = Plan::new(2 * MIB, 1);
        let Some(Claim::Primary { block }) = p.claim(0, 0.0, 1e6, &|_| 1e6) else {
            panic!()
        };
        p.release(block, 0);
        assert_eq!(
            p.claim(1, 1.0, 1e6, &|_| 1e6),
            Some(Claim::Primary { block })
        );
        for id in 0..p.blocks().len() as u64 {
            let end = p.block(id).unwrap().end;
            p.advance_to(id, end);
        }
        assert!(p.done());
    }

    impl Plan {
        fn clone_claim(
            &self,
            n: usize,
            now: f64,
            rate: f64,
            f: &dyn Fn(usize) -> f64,
        ) -> Option<Claim> {
            let mut c = Plan {
                blocks: self.blocks.clone(),
                next_id: self.next_id,
            };
            c.claim(n, now, rate, f)
        }
    }
}
