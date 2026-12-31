//! Hindsight byte lower bounds for Pleat records and checkpoints.
use std::collections::{BTreeMap, BTreeSet};

const BLOCK: u64 = 4096;
const DIFF: u64 = 89;
const DIFF_COST: u64 = 2 * DIFF;
const LAST_AGE: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct State {
    base: u64,
    age: u8,
}

impl State {
    fn fetch(self) -> u64 {
        if self.age == 0 {
            self.base
        } else {
            DIFF.saturating_add(self.base)
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Costs {
    cold: u64,
    free: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Estimate {
    pub cold: u64,
    pub free: u64,
    pub drained: u64,
    pub open: u64,
    pub pending: u64,
}

#[derive(Default)]
pub(super) struct Bounds {
    pairs: BTreeMap<u64, BTreeMap<State, Costs>>,
    pubs: Vec<BTreeMap<u64, u64>>,
}

impl Bounds {
    pub(super) fn observe(&mut self, reads: &[u64], writes: &[(u64, u64)]) {
        let mut unique = BTreeSet::new();
        for &pair in reads {
            if unique.insert(pair)
                && let Some(states) = self.pairs.get_mut(&pair)
            {
                for (state, cost) in states.iter_mut() {
                    cost.cold = cost.cold.saturating_add(state.fetch());
                }
            }
        }
        if !writes.is_empty() {
            self.pubs.push(writes.iter().copied().collect());
        }
        for &(pair, len) in writes {
            let full = len.saturating_add(1);
            let full_cost = full.saturating_mul(2);
            let states = self.pairs.entry(pair).or_default();
            if states.is_empty() {
                states.insert(
                    State { base: full, age: 0 },
                    Costs {
                        cold: full_cost,
                        free: full_cost,
                    },
                );
                continue;
            }
            let mut next = BTreeMap::new();
            let mut full_cold = u64::MAX;
            let mut full_free = u64::MAX;
            for (&state, &cost) in states.iter() {
                full_cold = full_cold.min(cost.cold);
                full_free = full_free.min(cost.free);
                if state.age < LAST_AGE {
                    insert_min(
                        &mut next,
                        State {
                            base: state.base,
                            age: state.age + 1,
                        },
                        Costs {
                            cold: cost.cold.saturating_add(DIFF_COST),
                            free: cost.free.saturating_add(DIFF_COST),
                        },
                    );
                }
            }
            insert_min(
                &mut next,
                State { base: full, age: 0 },
                Costs {
                    cold: full_cold.saturating_add(full_cost),
                    free: full_free.saturating_add(full_cost),
                },
            );
            *states = next;
        }
    }

    pub(super) fn finish(&mut self) -> Estimate {
        let mut cold = 0u64;
        let mut free = 0u64;
        for states in self.pairs.values_mut() {
            let mut pair_cold = u64::MAX;
            let mut pair_free = u64::MAX;
            for cost in states.values_mut() {
                pair_cold = pair_cold.min(cost.cold);
                pair_free = pair_free.min(cost.free);
                cost.cold = 0;
                cost.free = 0;
            }
            cold = cold.saturating_add(pair_cold);
            free = free.saturating_add(pair_free);
        }
        let (drained, open, pending) = self.checkpoint();
        self.pubs.clear();
        Estimate {
            cold,
            free,
            drained,
            open,
            pending,
        }
    }

    fn checkpoint(&self) -> (u64, u64, u64) {
        let n = self.pubs.len();
        let mut dp = vec![0u64; n + 1];
        for i in 1..=n {
            let one = rotation_cost(&self.pubs[i - 1..i]);
            let mut best = dp[i - 1].saturating_add(one);
            if i >= 2 {
                let two = rotation_cost(&self.pubs[i - 2..i]);
                best = best.min(dp[i - 2].saturating_add(two));
            }
            dp[i] = best;
        }
        let drained = dp[n];
        let mut open = drained;
        let mut pending = 0u64;
        for trailing in 1..=2usize.min(n) {
            let cost = dp[n - trailing];
            if cost < open {
                open = cost;
                pending = trailing as u64;
            }
        }
        (drained, open, pending)
    }
}

fn insert_min(map: &mut BTreeMap<State, Costs>, state: State, costs: Costs) {
    map.entry(state)
        .and_modify(|old| {
            old.cold = old.cold.min(costs.cold);
            old.free = old.free.min(costs.free);
        })
        .or_insert(costs);
}

fn rotation_cost(pubs: &[BTreeMap<u64, u64>]) -> u64 {
    let mut last = BTreeMap::new();
    for written in pubs {
        for (&pair, &len) in written {
            last.insert(pair, len);
        }
    }
    let sum = last
        .values()
        .fold(0u64, |total, &len| total.saturating_add(len));
    sum.div_ceil(BLOCK).saturating_mul(BLOCK).saturating_mul(2)
}

#[cfg(test)]
mod tests;
