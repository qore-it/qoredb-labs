use super::Workload;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub group_size: usize,
    pub requests: u64,
    pub positions: u64,
    pub durable_commits: u64,
    pub shared_commits: u64,
    pub shared_positions: u64,
    pub replays: u64,
    pub rejected: u64,
    pub failed: u64,
    pub largest_group: usize,
    pub isolated_batches: u64,
}

impl Publication {
    pub fn valid(&self, work: &Workload, width: usize) -> bool {
        self.fresh(work.total_commits() as u64, work.clients, width)
    }

    pub fn fresh(&self, n: u64, clients: usize, width: usize) -> bool {
        let p = self.shared_positions;
        let c = self.shared_commits;
        if self.group_size != width
            || self.requests != n
            || self.positions != n
            || self.replays != 0
            || self.rejected != 0
            || self.failed != 0
            || self.isolated_batches != 0
            || !(1..=width.min(clients)).contains(&self.largest_group)
            || p > n
            || c > n
            || self.durable_commits != n - p + c
        {
            return false;
        }
        if c == 0 {
            return p == 0 && self.largest_group == 1;
        }
        let largest = self.largest_group as u64;
        largest >= 2 && (largest + 2 * (c - 1)..=largest * c).contains(&p)
    }
}
