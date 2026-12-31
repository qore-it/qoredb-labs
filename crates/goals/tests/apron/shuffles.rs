//! Exhaust mixed-width shuffles. A seed block contains an entire full
//! leaf, whereas a later opening occupies just one decision position.
use super::lintel::factorial_check;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn visit(
    owners: &[usize],
    remaining: &mut [usize],
    issued: &mut Vec<usize>,
    seen: &mut BTreeSet<Vec<usize>>,
) {
    if remaining.iter().all(|&n| n == 0) {
        let mut cursor = 1 + 3 * owners.len();
        let mut used = vec![0; owners.len()];
        let mut slots = vec![0; issued.len()];
        let mut decode = vec![];
        for &id in issued.iter() {
            let idx = owners[..id].iter().sum::<usize>() + used[id];
            assert_eq!(slots[idx], 0);
            slots[idx] = cursor;
            cursor += if used[id] == 0 { 3 } else { 1 };
            used[id] += 1;
        }
        for (i, &n) in owners.iter().enumerate() {
            let start = owners[..i].iter().sum::<usize>();
            assert!(slots[start..start + n].windows(2).all(|w| w[0] < w[1]));
            for &at in &slots[start..start + n] {
                decode.push((at, i));
            }
        }
        decode.sort_unstable();
        assert!(decode.iter().map(|p| p.1).eq(issued.iter().copied()));
        assert!(seen.insert(slots));
        return;
    }
    for i in 0..owners.len() {
        if remaining[i] == 0 {
            continue;
        }
        remaining[i] -= 1;
        issued.push(i);
        visit(owners, remaining, issued, seen);
        issued.pop();
        remaining[i] += 1;
    }
}

pub fn verify() -> Value {
    let rows = [&[3, 3][..], &[3, 3, 2], &[3, 3, 3]].map(|owners| {
        let mut seen = BTreeSet::new();
        visit(owners, &mut owners.to_vec(), &mut vec![], &mut seen);
        let fact = |n: usize| (1..=n).product::<usize>();
        let choices =
            fact(owners.iter().sum()) / owners.iter().map(|&n| fact(n)).product::<usize>();
        assert_eq!(choices, seen.len());
        factorial_check(owners, choices);
        json!({"blocks":owners,"assignments":choices})
    });
    json!(rows)
}
