//! Exact minimum set cover for up to 64 worlds by u64 coverage masks.
//! Branch-and-bound over an uncovered mask with sound max-coverage and
//! disjoint-candidate-set packing lower bounds, plus memo of seen masks.

use std::collections::HashMap;

pub struct Exact {
    pub size: usize,
    pub codes: Vec<usize>,
    pub nodes: u64,
    pub filtered_sets: usize,
}

struct Search {
    sets: Vec<u64>,
    orig: Vec<usize>,
    universe: u64,
    cand: Vec<Vec<usize>>,
    cand_bits: Vec<u128>,
    order: Vec<usize>,
    seen: HashMap<u64, usize>,
    best_size: usize,
    best_codes: Vec<usize>,
    nodes: u64,
}

impl Search {
    fn greedy_from(&self, start: Option<usize>) -> Vec<usize> {
        let mut covered = 0u64;
        let mut chosen = Vec::new();
        if let Some(i) = start {
            covered |= self.sets[i];
            chosen.push(i);
        }
        while covered != self.universe {
            let mut best = None;
            let mut best_gain = 0u32;
            for (i, &s) in self.sets.iter().enumerate() {
                let gain = (s & !covered).count_ones();
                if gain > best_gain {
                    best_gain = gain;
                    best = Some(i);
                }
            }
            let Some(i) = best else { break };
            covered |= self.sets[i];
            chosen.push(i);
        }
        // Drop redundant picks from the end.
        for pos in (0..chosen.len()).rev() {
            let trial: u64 = chosen
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != pos)
                .fold(0, |m, (_, &c)| m | self.sets[c]);
            if trial == self.universe {
                chosen.remove(pos);
            }
        }
        chosen
    }

    fn lower_bound(&self, uncovered: u64) -> usize {
        let mut max_new = 0usize;
        for &s in &self.sets {
            max_new = max_new.max((s & uncovered).count_ones() as usize);
        }
        if max_new == 0 {
            return usize::MAX / 2;
        }
        let lb_max = (uncovered.count_ones() as usize).div_ceil(max_new);
        // Elements whose candidate-set families are pairwise disjoint need
        // distinct chosen sets. Greedy packing is a valid lower bound.
        let mut used = 0u128;
        let mut pack = 0usize;
        for &e in &self.order {
            if uncovered & (1u64 << e) != 0 {
                let cb = self.cand_bits[e];
                if cb & used == 0 {
                    used |= cb;
                    pack += 1;
                }
            }
        }
        lb_max.max(pack)
    }

    fn dfs(&mut self, covered: u64, chosen: &mut Vec<usize>) {
        self.nodes += 1;
        if chosen.len() >= self.best_size {
            return;
        }
        if covered == self.universe {
            self.best_size = chosen.len();
            self.best_codes = chosen.clone();
            return;
        }
        if self
            .seen
            .get(&covered)
            .is_some_and(|&prev| prev <= chosen.len())
        {
            return;
        }
        self.seen.insert(covered, chosen.len());

        let uncovered = self.universe & !covered;
        let lb = self.lower_bound(uncovered);
        if chosen.len() + lb >= self.best_size {
            return;
        }
        // Branch on the uncovered element with the fewest candidate sets.
        let mut pick = None;
        for &e in &self.order {
            if uncovered & (1u64 << e) != 0 {
                pick = Some(e);
                break;
            }
        }
        let Some(e) = pick else { return };
        let mut options = self.cand[e].clone();
        options.sort_by_key(|&i| std::cmp::Reverse((self.sets[i] & uncovered).count_ones()));
        for i in options {
            let gain = (self.sets[i] & uncovered).count_ones();
            if gain == 0 {
                continue;
            }
            chosen.push(i);
            self.dfs(covered | self.sets[i], chosen);
            chosen.pop();
            if self.best_size == chosen.len() + 1 && gain == uncovered.count_ones() {
                // Found an equal-depth completion at this branch; no better here.
                break;
            }
        }
    }
}

/// `sets[i]` is the coverage mask for original code `i`.
pub fn minimum_cover(sets: &[u64], worlds: usize) -> Exact {
    let universe = if worlds == 64 {
        u64::MAX
    } else {
        (1u64 << worlds) - 1
    };
    assert!(worlds <= 64);
    // Drop empty, duplicate and dominated sets; same unit cost means any
    // cover using a dominated set has an equal-size replacement.
    let mut keep = Vec::new();
    for i in 0..sets.len() {
        if sets[i] == 0 {
            continue;
        }
        let mut dominated = false;
        for j in 0..sets.len() {
            if i == j || sets[j] == 0 {
                continue;
            }
            if sets[i] & !sets[j] == 0 && (sets[i] != sets[j] || j < i) {
                dominated = true;
                break;
            }
        }
        if !dominated {
            keep.push(i);
        }
    }
    let filtered: Vec<u64> = keep.iter().map(|&i| sets[i]).collect();
    let orig = keep.clone();
    let n_sets = filtered.len();
    assert!(n_sets <= 128);
    let mut cand = vec![Vec::new(); worlds];
    let mut cand_bits = vec![0u128; worlds];
    for (si, &s) in filtered.iter().enumerate() {
        for e in 0..worlds {
            if s & (1u64 << e) != 0 {
                cand[e].push(si);
                cand_bits[e] |= 1u128 << si;
            }
        }
    }
    let mut order: Vec<usize> = (0..worlds).collect();
    order.sort_by_key(|&e| (cand[e].len(), e));

    let mut search = Search {
        sets: filtered,
        orig,
        universe,
        cand,
        cand_bits,
        order,
        seen: HashMap::new(),
        best_size: usize::MAX,
        best_codes: Vec::new(),
        nodes: 0,
    };
    let mut best = search.greedy_from(None);
    for start in 0..n_sets {
        let trial = search.greedy_from(Some(start));
        if trial.len() < best.len() {
            best = trial;
        }
    }
    search.best_size = best.len();
    search.best_codes = best;
    let mut chosen = Vec::new();
    search.dfs(0, &mut chosen);
    assert!(!search.best_codes.is_empty());
    let codes = search.best_codes.iter().map(|&i| search.orig[i]).collect();
    Exact {
        size: search.best_size,
        codes,
        nodes: search.nodes,
        filtered_sets: n_sets,
    }
}
