//! Compare ready-only routing with a bounded search on immutable local lengths.
use super::*;
use std::cmp::Reverse;
#[cfg(test)]
mod tests;

pub(super) const WIDTH: usize = 9;
const STEPS: u64 = 32;
const PAIRS: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

fn edges(mask: u8) -> [usize; 6] {
    std::array::from_fn(|i| {
        let (x, y) = PAIRS[i];
        4 * i + 2 * usize::from((mask >> x) & 1) + usize::from((mask >> y) & 1)
    })
}

#[derive(Clone, Copy, Default)]
struct Links([u64; 24]);

impl Links {
    fn add(mut self, mask: u8, size: u64) -> Self {
        for i in edges(mask) {
            self.0[i] += size;
        }
        self
    }

    fn remove(mut self, mask: u8, size: u64) -> Self {
        for i in edges(mask) {
            self.0[i] -= size;
        }
        self
    }

    fn rank(mut self) -> [u64; 24] {
        self.0.sort_unstable_by(|a, b| b.cmp(a));
        self.0
    }

    fn online(&self, loads: &[u64; 16]) -> u8 {
        (0..16)
            .min_by_key(|&mask| {
                let mut affected = edges(mask).map(|i| self.0[i]);
                affected.sort_unstable_by(|a, b| b.cmp(a));
                (affected, loads[mask as usize], mask)
            })
            .expect("sixteen slot patterns")
    }
}

struct Candidate {
    masks: [u8; WIDTH],
    links: Links,
}

impl Candidate {
    fn improve(&mut self, order: &[usize], sizes: &[u64]) -> bool {
        let mut rank = self.links.rank();
        let mut best = None;
        let mut take = |links: Links, i: usize, mask: u8, swap: Option<usize>| {
            let score = links.rank();
            if score < rank {
                rank = score;
                best = Some((links, i, mask, swap));
            }
        };
        for (at, &i) in order.iter().enumerate() {
            let a = self.masks[i];
            let rest = self.links.remove(a, sizes[i]);
            for m in 0..16 {
                if a != m {
                    take(rest.add(m, sizes[i]), i, m, None);
                }
            }
            for &j in &order[..at] {
                let b = self.masks[j];
                if a == b || sizes[i] == sizes[j] {
                    continue;
                }
                let swapped = rest.remove(b, sizes[j]).add(b, sizes[i]).add(a, sizes[j]);
                take(swapped, i, b, Some(j));
            }
        }
        let Some((links, i, m, swap)) = best else {
            return false;
        };
        if let Some(j) = swap {
            self.masks[j] = self.masks[i];
        }
        self.masks[i] = m;
        self.links = links;
        true
    }
}

/// Return only the first decision; no subsequent position is reserved.
pub(super) fn choose(mut loads: [u64; 16], sizes: &[u64]) -> Result<(u8, u64)> {
    if !(1..=WIDTH).contains(&sizes.len()) || sizes.contains(&0) {
        return Err(Error::Corrupt("invalid coded planning horizon"));
    }
    loads
        .iter()
        .chain(sizes)
        .try_fold(0u64, |s, &n| s.checked_add(n))
        .ok_or(Error::Corrupt("coded planning volume overflow"))?;
    let mut base = Links::default();
    for (mask, n) in loads.iter().enumerate() {
        base = base.add(mask as u8, *n);
    }
    let first = base.online(&loads);
    if sizes.len() == 1 {
        return Ok((first, 0));
    }
    let mut greedy = base;
    for &h in sizes {
        let m = greedy.online(&loads);
        greedy = greedy.add(m, h);
        loads[m as usize] += h;
    }
    let mut trial = Candidate {
        masks: [0; WIDTH],
        links: base,
    };
    let mut order: [usize; WIDTH] = std::array::from_fn(|i| i);
    let order = &mut order[..sizes.len()];
    order.sort_unstable_by_key(|&i| (Reverse(sizes[i]), i));
    for &i in order.iter() {
        let h = sizes[i];
        let m = (0..16)
            .min_by_key(|&m| trial.links.add(m, h).rank())
            .expect("sixteen masks");
        trial.masks[i] = m;
        trial.links = trial.links.add(m, h);
    }
    let mut edits = 0;
    while edits < STEPS && trial.improve(order, sizes) {
        edits += 1;
    }
    let mask = if trial.links.rank() < greedy.rank() {
        trial.masks[0]
    } else {
        first
    };
    Ok((mask, edits))
}
