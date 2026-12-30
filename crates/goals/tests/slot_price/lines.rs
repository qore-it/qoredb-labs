//! A filled slot consists of independent pieces, each resident on
//! exactly one line. Count a distinct touched line once per update.
use super::{
    ledger::{Params, RECEIPT_CHECKS},
    planes::{self, Fixed, UNIT},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn minimum(rows: usize, lines: usize) -> usize {
    rows.max((3 * rows).saturating_sub(2 * lines))
}

// No component formula used here. Allocate three 8-byte chunks
// across any lines with space, reducing only by line permutation.
fn enumerate(n: usize) -> usize {
    let cap = 4 * n / 3;
    let mut states = BTreeMap::from([(vec![0u8; n], 0usize)]);
    for r in 1..=cap {
        let mut next = BTreeMap::new();
        for (fill, cost) in states {
            for a in 0..n {
                for b in a..n {
                    for c in b..n {
                        let mut used = fill.clone();
                        for x in [a, b, c] {
                            used[x] += 1;
                        }
                        if used.iter().any(|&v| v > 4) {
                            continue;
                        }
                        used.sort_unstable();
                        let score = cost + 1 + usize::from(a != b) + usize::from(b != c);
                        let best = next.entry(used).or_insert(usize::MAX);
                        *best = (*best).min(score);
                    }
                }
            }
        }
        assert_eq!(next.values().min(), Some(&minimum(r, n)));
        states = next;
    }
    cap
}

// Four tightly packed slots consume three lines; each remaining
// slot gets its own. Check every isolated update and all other bytes.
fn pack(rows: usize) -> usize {
    let groups = rows.saturating_sub(16);
    let mut image = [0u8; 512];
    let mut count = 0;
    for i in 0..rows {
        let at = if i < 4 * groups {
            24 * i
        } else {
            32 * (i - groups)
        };
        let mut next = image;
        assert_eq!(&next[at..at + 24], &[0; 24]);
        next[at..at + 24].fill((i + 1) as u8);
        count += image
            .chunks(32)
            .zip(next.chunks(32))
            .filter(|(a, b)| a != b)
            .count();
        image = next;
    }
    for i in 0..rows {
        assert_eq!(
            image.iter().filter(|&&x| usize::from(x) == i + 1).count(),
            24
        );
    }
    assert_eq!(count, minimum(rows, 16));
    count
}

pub fn verify() -> Value {
    let checked: usize = (1..=8).map(enumerate).sum();
    let counts = (1..=21).map(pack).collect::<Vec<_>>();
    assert_eq!(counts[20], 31);
    json!({"independent_small_cases":checked,"minimum_touches_by_fill":counts})
}

// Costs per slot are mixed using slot fractions, not page fractions.
// Verify pointwise dominance before taking the worst loss and before
// choosing placements, so an arbitrary mixture is covered too.
pub fn dominance(p: &Params, f: &Fixed) -> Value {
    let mut checks = 0;
    let mut smallest = u128::MAX;
    for code in planes::codes(true) {
        for byte_rate in code.retained(p, 1) {
            let stock = 512 * f.n * byte_rate;
            let touch = 32 * 7 * RECEIPT_CHECKS * UNIT;
            let full = stock + touch * 31;
            for r in 1..21 {
                let test = stock + touch * minimum(r, 16) as u128;
                let gap = 21 * test - r as u128 * full;
                assert!(gap > 0);
                smallest = smallest.min(gap / (r as u128 * 21 * UNIT));
                checks += 1;
            }
        }
    }
    json!({"inequalities":checks,"best_fill":21,"minimum_improvement_floor_bps":smallest})
}
