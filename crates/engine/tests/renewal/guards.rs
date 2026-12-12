use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scheme {
    Reverse,
    Frontier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Generation {
    Original,
    Replacement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket(pub Generation, pub u64);

#[derive(Debug, Default, Serialize)]
pub struct Work {
    pub issued: usize,
    pub release_attempts: usize,
    pub released: usize,
    pub index_probes: usize,
    pub index_writes: usize,
    pub frontier_writes: usize,
    pub peak_entries: usize,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Ledger {
    issued: u64,
    state: Index,
}

#[derive(Debug, Serialize, Deserialize)]
enum Index {
    Reverse { live: BTreeSet<u64> },
    Frontier { through: u64, gaps: BTreeSet<u64> },
}

impl Ledger {
    pub fn new(scheme: Scheme) -> Self {
        let state = match scheme {
            Scheme::Reverse => Index::Reverse {
                live: BTreeSet::new(),
            },
            Scheme::Frontier => Index::Frontier {
                through: 0,
                gaps: BTreeSet::new(),
            },
        };
        Self { issued: 0, state }
    }

    pub fn issue(&mut self, cost: &mut Work) -> u64 {
        self.issued += 1;
        cost.issued += 1;
        if let Index::Reverse { live } = &mut self.state {
            cost.index_probes += 1;
            assert!(live.insert(self.issued));
            cost.index_writes += 1;
        }
        self.issued
    }

    pub fn valid(&self, n: u64) -> bool {
        if n == 0 || n > self.issued {
            return false;
        }
        match &self.state {
            Index::Reverse { live } => live.contains(&n),
            Index::Frontier { through, gaps } => n > *through && !gaps.contains(&n),
        }
    }

    pub fn release(&mut self, n: u64, cost: &mut Work) -> bool {
        cost.release_attempts += 1;
        if n == 0 || n > self.issued {
            return false;
        }
        match &mut self.state {
            Index::Reverse { live } => {
                cost.index_probes += 1;
                if !live.remove(&n) {
                    return false;
                }
                cost.index_writes += 1;
            }
            Index::Frontier { through, gaps } => {
                if n <= *through {
                    return false;
                }
                if n != *through + 1 {
                    cost.index_probes += 1;
                    if !gaps.insert(n) {
                        return false;
                    }
                    cost.index_writes += 1;
                } else {
                    *through = n;
                    while *through < self.issued {
                        cost.index_probes += 1;
                        if !gaps.remove(&(*through + 1)) {
                            break;
                        }
                        cost.index_writes += 1;
                        *through += 1;
                    }
                    cost.frontier_writes += 1;
                }
            }
        }
        cost.released += 1;
        true
    }

    pub fn drained(&self) -> bool {
        match &self.state {
            Index::Reverse { live } => live.is_empty(),
            Index::Frontier { through, .. } => *through == self.issued,
        }
    }

    pub fn entries(&self) -> usize {
        match &self.state {
            Index::Reverse { live } => live.len(),
            Index::Frontier { gaps, .. } => gaps.len(),
        }
    }
}
