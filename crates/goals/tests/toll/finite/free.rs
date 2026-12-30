//! Negative control: free cache relocation between turns, without refill cost.

use super::game::{Config, build};

pub(super) fn values(cfg: &Config) -> Vec<u64> {
    let t = build(cfg, false);
    let ns = t.states.len();
    let nt = t.types.len();
    let np = 1usize << cfg.m;
    let nc = t.caches.len();
    let mut prev = vec![0u64; ns];
    let mut vals = Vec::with_capacity(cfg.tmax);
    for _ in 0..cfg.tmax {
        let mut cur = vec![u64::MAX; ns];
        for si in 0..ns {
            let mut best_cache = u64::MAX;
            for ci in 0..nc {
                let mut worst = 0u64;
                for oi in 0..nt {
                    let mut best = u64::MAX;
                    for pubs in 0..np {
                        let sj = t.next[(si * nt + oi) * np + pubs];
                        if sj == usize::MAX {
                            continue;
                        }
                        let v = t.pub_cost[ci][pubs] + prev[sj];
                        if v < best {
                            best = v;
                        }
                    }
                    assert!(best != u64::MAX, "no legal planner action");
                    if best > worst {
                        worst = best;
                    }
                }
                if worst < best_cache {
                    best_cache = worst;
                }
            }
            cur[si] = best_cache;
        }
        vals.push(cur[t.empty]);
        prev = cur;
    }
    vals
}
