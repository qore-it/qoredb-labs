//! Exact paid-refill minimax game for causal weighted refresh.

use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone)]
pub(super) struct Config {
    pub(super) m: usize,
    pub(super) d: usize,
    pub(super) p: Vec<u64>,
    pub(super) num: u64,
    pub(super) den: u64,
    pub(super) z: u64,
    pub(super) h: usize,
    pub(super) c: u64,
    pub(super) tmax: usize,
}

impl Config {
    pub(super) fn q(&self) -> Vec<u64> {
        self.p
            .iter()
            .map(|&x| (self.num * x).div_ceil(self.den))
            .collect()
    }

    pub(super) fn types(&self) -> Vec<u32> {
        (0u32..(1u32 << self.m))
            .filter(|x| x.count_ones() as usize == self.d)
            .collect()
    }

    pub(super) fn r(&self) -> u64 {
        let mut q = self.q();
        q.sort_unstable_by_key(|&x| std::cmp::Reverse(x));
        let sum: u64 = q.iter().sum();
        let top: u64 = q.iter().take(self.d - 1).sum();
        sum.saturating_sub(self.z).saturating_sub(top)
    }

    pub(super) fn label(&self) -> Value {
        json!({"m": self.m, "d": self.d, "p": self.p, "a": [self.num, self.den],
            "c": self.c, "z": self.z, "h": self.h, "tmax": self.tmax,
            "q": self.q(), "r": self.r()})
    }
}

pub(super) struct Bound {
    pub(super) num: u64,
    pub(super) den: u64,
    pub(super) r: u64,
    pub(super) stronger: bool,
    pub(super) r_zero: bool,
}

pub(super) fn bound(cfg: &Config) -> Bound {
    let r = cfg.r();
    if cfg.h == 0 {
        let lam = if r > 0 { cfg.c + 1 } else { cfg.c };
        return Bound {
            num: lam,
            den: 1,
            r,
            stronger: false,
            r_zero: r == 0,
        };
    }
    let dh = cfg.d as u64 * cfg.h as u64;
    let stronger = r > (cfg.c + 1) * dh;
    let (num, den) = if stronger {
        (cfg.c + 1, 1)
    } else if r >= cfg.c * dh {
        (cfg.c, 1)
    } else {
        (r, dh)
    };
    Bound {
        num,
        den,
        r,
        stronger,
        r_zero: r == 0,
    }
}

fn cache_vectors(cap: &[u64], z: u64) -> Vec<Vec<u64>> {
    fn rec(i: usize, left: u64, cap: &[u64], cur: &mut Vec<u64>, out: &mut Vec<Vec<u64>>) {
        if i == cap.len() {
            out.push(cur.clone());
            return;
        }
        for v in 0..=cap[i].min(left) {
            cur[i] = v;
            rec(i + 1, left - v, cap, cur, out);
        }
    }
    let mut out = Vec::new();
    let mut cur = vec![0; cap.len()];
    rec(0, z, cap, &mut cur, &mut out);
    out
}

fn pending_states(k: usize, h: usize) -> Vec<Vec<u8>> {
    fn rec(i: usize, left: usize, k: usize, cur: &mut Vec<u8>, out: &mut Vec<Vec<u8>>) {
        if i == k {
            out.push(cur.clone());
            return;
        }
        for n in 0..=left {
            cur[i] = n as u8;
            rec(i + 1, left - n, k, cur, out);
        }
    }
    let mut out = Vec::new();
    let mut cur = vec![0; k];
    rec(0, h, k, &mut cur, &mut out);
    out
}

fn encode(c: &[u8], base: usize) -> usize {
    c.iter()
        .enumerate()
        .fold(0, |a, (i, &x)| a + usize::from(x) * base.pow(i as u32))
}

struct ClearCtx<'a> {
    offered: &'a [u8],
    touched: &'a [bool],
    h: usize,
    base: usize,
    map: &'a HashMap<usize, usize>,
    cur: Vec<u8>,
    out: Vec<usize>,
}

impl ClearCtx<'_> {
    fn rec(&mut self, j: usize, sum: usize) {
        if j == self.offered.len() {
            if let Some(&idx) = self.map.get(&encode(&self.cur, self.base))
                && !self.out.contains(&idx)
            {
                self.out.push(idx);
            }
            return;
        }
        if self.touched[j] {
            for k in 0..=self.offered[j] {
                let k = usize::from(k);
                if sum + k > self.h {
                    break;
                }
                self.cur[j] = k as u8;
                self.rec(j + 1, sum + k);
            }
        } else if sum + usize::from(self.offered[j]) <= self.h {
            self.cur[j] = self.offered[j];
            self.rec(j + 1, sum + usize::from(self.offered[j]));
        }
    }
}

pub(super) struct Tables {
    pub(super) states: Vec<Vec<u8>>,
    pub(super) empty: usize,
    pub(super) caches: Vec<Vec<u64>>,
    pub(super) types: Vec<u32>,
    pub(super) pub_cost: Vec<Vec<u64>>,
    pub(super) next: Vec<usize>,
    pub(super) partial: Option<Vec<Vec<usize>>>,
    pub(super) move_cost: Vec<u64>,
    pub(super) proactive: u64,
    pub(super) partial_moves: u64,
}

pub(super) fn build(cfg: &Config, want_partial: bool) -> Tables {
    let types = cfg.types();
    let states = pending_states(types.len(), cfg.h);
    let base = cfg.h + 2;
    let mut map = HashMap::new();
    for (i, s) in states.iter().enumerate() {
        map.insert(encode(s, base), i);
    }
    let empty = map[&0];
    let q = cfg.q();
    let caches = cache_vectors(&q, cfg.z);
    let np = 1usize << cfg.m;
    let ns = states.len();
    let nt = types.len();
    let nc = caches.len();

    let mut pub_cost = vec![vec![0u64; np]; nc];
    for (ci, z) in caches.iter().enumerate() {
        for (pubs, slot) in pub_cost[ci].iter_mut().enumerate() {
            let mut cost = 0u64;
            for (i, &zi) in z.iter().enumerate() {
                if (pubs >> i) & 1 == 1 {
                    cost += cfg.c + q[i] - zi;
                }
            }
            *slot = cost;
        }
    }

    let mut move_cost = vec![0u64; nc * nc * np];
    for (ci, z) in caches.iter().enumerate() {
        for (cj, z2) in caches.iter().enumerate() {
            let inc: Vec<u64> = z2
                .iter()
                .zip(z.iter())
                .map(|(b, a)| b.saturating_sub(*a))
                .collect();
            let total: u64 = inc.iter().sum();
            for pubs in 0..np {
                let saved: u64 = inc
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| (pubs >> i) & 1 == 1)
                    .map(|(_, &v)| v)
                    .sum();
                move_cost[(ci * nc + cj) * np + pubs] = total - saved;
            }
        }
    }

    let mut next = vec![usize::MAX; ns * nt * np];
    let mut partial = want_partial.then(|| vec![Vec::new(); ns * nt * np]);
    let mut proactive = 0u64;
    let mut partial_moves = 0u64;
    for (si, state) in states.iter().enumerate() {
        for oi in 0..nt {
            let mut offered = state.clone();
            offered[oi] += 1;
            let offered_size: usize = offered.iter().map(|&x| usize::from(x)).sum();
            for pubs in 0..np {
                let key = (si * nt + oi) * np + pubs;
                if pubs != 0 && offered_size <= cfg.h {
                    proactive += 1;
                }
                let touched: Vec<bool> = types.iter().map(|&m| m & (pubs as u32) != 0).collect();
                let mut after = offered.clone();
                for j in 0..nt {
                    if touched[j] {
                        after[j] = 0;
                    }
                }
                let total: usize = after.iter().map(|&x| usize::from(x)).sum();
                if total <= cfg.h
                    && let Some(&idx) = map.get(&encode(&after, base))
                {
                    next[key] = idx;
                }
                if let Some(pl) = &mut partial {
                    let mut ctx = ClearCtx {
                        offered: &offered,
                        touched: &touched,
                        h: cfg.h,
                        base,
                        map: &map,
                        cur: vec![0u8; nt],
                        out: Vec::new(),
                    };
                    ctx.rec(0, 0);
                    partial_moves += ctx.out.len() as u64;
                    pl[key] = ctx.out;
                }
            }
        }
    }

    Tables {
        states,
        empty,
        caches,
        types,
        pub_cost,
        next,
        partial,
        move_cost,
        proactive,
        partial_moves,
    }
}

#[derive(Default)]
pub(super) struct Work {
    pub(super) actions: u64,
    pub(super) offers: u64,
    pub(super) cache_moves: u64,
}

pub(super) fn solve_paid(t: &Tables, cfg: &Config, partial: bool, work: &mut Work) -> Vec<u64> {
    let ns = t.states.len();
    let nt = t.types.len();
    let np = 1usize << cfg.m;
    let nc = t.caches.len();
    let mut prev = vec![0u64; ns * nc];
    let mut best_next = vec![0u64; ns * nc * np];
    let mut cur = vec![0u64; ns * nc];
    let mut vals = Vec::with_capacity(cfg.tmax);
    for _ in 0..cfg.tmax {
        for sj in 0..ns {
            for ci in 0..nc {
                for pubs in 0..np {
                    let mut best = u64::MAX;
                    for cj in 0..nc {
                        work.cache_moves += 1;
                        let v = t.move_cost[(ci * nc + cj) * np + pubs] + prev[sj * nc + cj];
                        if v < best {
                            best = v;
                        }
                    }
                    best_next[(sj * nc + ci) * np + pubs] = best;
                }
            }
        }
        for si in 0..ns {
            for ci in 0..nc {
                let mut worst = 0u64;
                for oi in 0..nt {
                    work.offers += 1;
                    let mut best = u64::MAX;
                    for pubs in 0..np {
                        let key = (si * nt + oi) * np + pubs;
                        if partial {
                            for &sj in &t.partial.as_ref().unwrap()[key] {
                                work.actions += 1;
                                let v =
                                    t.pub_cost[ci][pubs] + best_next[(sj * nc + ci) * np + pubs];
                                if v < best {
                                    best = v;
                                }
                            }
                        } else {
                            let sj = t.next[key];
                            if sj != usize::MAX {
                                work.actions += 1;
                                let v =
                                    t.pub_cost[ci][pubs] + best_next[(sj * nc + ci) * np + pubs];
                                if v < best {
                                    best = v;
                                }
                            }
                        }
                    }
                    assert!(best != u64::MAX, "no legal planner action");
                    if best > worst {
                        worst = best;
                    }
                }
                cur[si * nc + ci] = worst;
            }
        }
        let start = cur[t.empty * nc..(t.empty + 1) * nc]
            .iter()
            .copied()
            .min()
            .unwrap();
        vals.push(start);
        std::mem::swap(&mut prev, &mut cur);
    }
    vals
}
