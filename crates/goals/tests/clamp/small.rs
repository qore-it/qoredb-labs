//! Independent rank replay with separately varied adjacent cut pairs.
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Default)]
struct Leaves(Vec<Vec<usize>>);

impl Leaves {
    fn put(&mut self, key: usize, b: usize, d: usize) -> usize {
        if self.0.is_empty() {
            self.0.push(vec![key]);
            return 1;
        }
        let i = self.0.partition_point(|v| v[0] <= key).saturating_sub(1);
        let end = self
            .0
            .iter()
            .enumerate()
            .filter(|(j, v)| v.len() < b && j.abs_diff(i) <= d)
            .min_by_key(|(j, _)| (j.abs_diff(i), *j < i))
            .map(|(j, _)| j)
            .unwrap_or_else(|| {
                self.0.insert(i + 1, vec![]);
                i + 1
            });
        assert!(end >= i, "right-only witness");
        let mut carry = key;
        let mut writes = 0;
        for (j, row) in self.0.iter_mut().enumerate().take(end + 1).skip(i) {
            if j < end && carry > *row.last().unwrap() {
                continue;
            }
            row.push(carry);
            row.sort_unstable();
            writes += 1;
            if j < end {
                carry = row.pop().unwrap();
            }
        }
        assert!(self.0.windows(2).all(|w| w[0].last().unwrap() < &w[1][0]));
        writes
    }
}

fn case(b: usize, d: usize, p: usize) -> (usize, usize) {
    let gap = 2 * d - 1;
    let f = 1 + (p - 1) * gap;
    let mut seed = (1..=f * b).map(|j| j * 64).collect::<Vec<_>>();
    for i in (0..p).rev() {
        seed.push(64 * b * (1 + i * gap) + 32);
    }
    let mut shape = Leaves::default();
    for &k in &seed {
        shape.put(k, b, d);
    }
    assert_eq!(shape.0.len(), f + p);
    let mut fresh = vec![];
    for i in 1..p {
        let target = 1 + i * 2 * d - d;
        for j in 1..b {
            fresh.push(shape.0[target][0] + j);
        }
    }
    let full: Vec<_> = shape
        .0
        .iter()
        .enumerate()
        .filter(|(_, v)| v.len() == b)
        .map(|(i, _)| i)
        .collect();
    let pairs = full[..f - 1]
        .iter()
        .map(|&i| {
            let pair = (*shape.0[i].last().unwrap(), shape.0[i + 1][0]);
            assert!(!fresh.iter().any(|&x| pair.0 < x && x < pair.1));
            (pair, i)
        })
        .collect::<Vec<_>>();
    let mut signatures = BTreeSet::new();
    let mut writes = 0;
    for word in 0..1usize << (f - 1) {
        let coordinate = |key| {
            for (j, &((left, right), _)) in pairs.iter().enumerate() {
                if key == left || key == right {
                    return left * 8 + 2 * ((word >> j) & 1) + usize::from(key == right);
                }
            }
            key * 8
        };
        let mut q = Leaves::default();
        for &k in &seed {
            q.put(coordinate(k), b, d);
        }
        let mut required = vec![];
        for &((left, right), i) in &pairs {
            let x = coordinate(left);
            assert_eq!(coordinate(right), x + 1);
            assert_eq!(q.0[i].last(), Some(&x));
            assert_eq!(q.0[i + 1][0], x + 1);
            required.push(x + 1);
        }
        assert!(signatures.insert(required));
        for &k in &fresh {
            assert_eq!(coordinate(k), 8 * k);
            let change = q.put(coordinate(k), b, d);
            assert_eq!(change, d + 1);
            writes += change;
        }
    }
    (signatures.len(), writes)
}

fn long_carries() -> usize {
    let mut changes = 0;
    for d in [11, 20, 100] {
        for b in [4, 8] {
            let mut q = Leaves::default();
            for j in 1..=12 * b {
                q.put(j * 32, b, d);
            }
            for _ in 0..6 {
                let top = q.0.last().unwrap()[b - 1] + 32;
                assert_eq!(q.put(top, b, d), 1);
                let gap = d.min(q.0.len() - 1);
                let target = q.0.len() - 1 - gap;
                for _ in 1..b {
                    // Relabel ranks rather than assuming infinitely many
                    // fractional names between two fixed integers.
                    for (i, key) in q.0.iter_mut().flatten().enumerate() {
                        *key = (i + 1) * 32;
                    }
                    let x = q.0[target][0] + 1;
                    let cells = q.put(x, b, d);
                    assert_eq!(cells, gap + 1);
                    changes += cells;
                }
                assert!(q.0.iter().all(|v| v.len() == b));
            }
        }
    }
    changes
}

pub fn verify() -> Value {
    let mut histories = 0;
    let mut writes = 0;
    for b in 3..=5 {
        for d in 1..=2 {
            for p in [2, 3] {
                let (h, w) = case(b, d, p);
                histories += h;
                writes += w;
            }
        }
    }
    // With a gap, the same monotone separator covers both histories.
    for (a, b) in [(0, 2), (1, 3)] {
        let route = |x| usize::from(x >= 2);
        assert_eq!((route(a), route(b)), (0, 1));
    }
    json!({"grids":12,"histories":histories,"changed_cells":writes,"shared_gapped_cut":2,
        "long_carry_changes":long_carries()})
}
