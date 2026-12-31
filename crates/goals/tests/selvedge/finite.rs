//! Independent labelled-arena DP. No sorted-age or earliest-overflow shortcut.
use super::calendar;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn exact(count: usize, caps: &[u128]) -> Vec<u128> {
    let mut states = BTreeMap::from([(vec![0u8; count], 0u128)]);
    let mut costs = vec![];
    for &cap in caps {
        let mut next = BTreeMap::<Vec<u8>, u128>::new();
        for (old, cost) in states {
            for mask in 0..1u32 << count {
                let ages = old
                    .iter()
                    .enumerate()
                    .map(|(i, &x)| if mask >> i & 1 == 1 { 0 } else { x + 1 })
                    .collect::<Vec<_>>();
                if ages.iter().copied().map(u128::from).sum::<u128>() <= cap {
                    let v = cost + u128::from(mask.count_ones());
                    let best = next.entry(ages).or_insert(v);
                    *best = (*best).min(v);
                }
            }
        }
        costs.push(*next.values().min().unwrap());
        states = next;
    }
    costs
}

pub fn verify() -> Value {
    let (mut cells, mut prefixes, mut strict, mut drain) = (0, 0, 0, 0);
    for (count, days) in [(1, 5), (2, 4), (3, 3), (4, 3)] {
        let max: usize = (1..=days).map(|t| count * t + 1).product();
        for mut code in 0..max {
            let limits: Vec<_> = (1..=days)
                .map(|i| {
                    let radix = count * i + 1;
                    let x = code % radix;
                    code /= radix;
                    x as u128
                })
                .collect();
            let optimal = exact(count, &limits);
            let plan = calendar::schedule(count as u128, &limits);
            let mut sum = 0;
            for (lower, paid) in optimal.iter().zip(&plan.costs) {
                sum += paid;
                assert_eq!(sum, *lower);
                prefixes += 1;
            }
            cells += 1;
            strict += usize::from(plan.synchronous > sum);
            drain += usize::from(limits[days - 1] == 0);
        }
    }
    assert!(strict > 0 && drain > 0);
    let example = calendar::schedule(3, &[3, 4, 3, 1]);
    assert_eq!(example.total(), *exact(3, &[3, 4, 3, 1]).last().unwrap());
    let longer = [4, 2, 2, 5, 0, 3, 4, 2, 2, 1, 0, 3, 3, 0];
    let stress = calendar::schedule(6, &longer);
    let mut prefix = 0;
    for (&v, k) in stress.costs.iter().zip(exact(6, &longer)) {
        prefix += v;
        assert_eq!(prefix, k);
    }
    assert!(prefix > 6 * 3);
    json!({"schedules":cells,"prefixes":prefixes,"fully_drained_ages":drain,
        "better_than_synchronous":strict,"example_three":example.report(),
        "six_by_fourteen":stress.report()})
}
