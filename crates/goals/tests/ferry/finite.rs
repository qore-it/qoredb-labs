//! Independent small counts. Enumerate permutations of known IDs
//! into target classes instead of multiplying the number of choices.
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn factorial(n: usize) -> u128 {
    (1..=n as u128).product()
}

fn pieces(n: usize, width: usize) -> Vec<usize> {
    (0..n).step_by(width).map(|i| width.min(n - i)).collect()
}

fn assign(order: &mut [usize], at: usize, ends: &[usize], answers: &mut BTreeSet<Vec<usize>>) {
    if at == order.len() {
        let mut labels = vec![0; at];
        for (i, &key) in order.iter().enumerate() {
            labels[key] = ends.iter().position(|&end| i < end).unwrap();
        }
        answers.insert(labels);
        return;
    }
    for i in at..order.len() {
        order.swap(i, at);
        assign(order, at + 1, ends, answers);
        order.swap(i, at);
    }
}

fn cost(classes: &[usize]) -> u128 {
    factorial(classes.iter().sum()) / classes.iter().map(|&n| factorial(n)).product::<u128>()
}

fn counts() -> usize {
    let mut distinct = BTreeSet::new();
    for (d, w, m) in [(2, 1, 4), (2, 2, 4), (3, 2, 2), (4, 3, 2), (4, 1, 2)] {
        for t in 1..=m {
            for mask in 0..1 << t {
                let mut sizes = vec![];
                let mut open = 0;
                for j in 0..t {
                    open += 1;
                    if mask & (1 << j) != 0 {
                        sizes.push(open * d);
                        open = 0;
                    }
                }
                for _ in 0..open {
                    sizes.extend(pieces(d, w));
                }
                distinct.insert(sizes);
            }
        }
    }
    for sizes in &distinct {
        let mut order = (0..sizes.iter().sum()).collect::<Vec<_>>();
        let mut answers = BTreeSet::new();
        let ends = sizes
            .iter()
            .scan(0, |p, s| {
                *p += s;
                Some(*p)
            })
            .collect::<Vec<_>>();
        assign(&mut order, 0, &ends, &mut answers);
        assert_eq!(answers.len() as u128, cost(sizes));
    }
    distinct.len()
}

fn replay(mask: usize, m: usize, d: usize, tiles: &[usize]) -> u128 {
    let mut high = 1;
    let mut previous = 1;
    let mut pair_bits = 0;
    let daily = factorial(m * d)
        / factorial((m - 1) * d)
        / tiles.iter().map(|&n| factorial(n)).product::<u128>();
    let bits = |n: u128| u128::BITS - (n - 1).leading_zeros();
    let mut closed = vec![];
    let mut live = vec![];
    for i in 0..m {
        live.extend_from_slice(tiles);
        if mask & (1 << i) != 0 {
            closed.push(live.iter().sum());
            live.clear();
        }
        let mut all = closed.clone();
        all.extend_from_slice(&live);
        assert_eq!(all.iter().sum::<usize>(), (i + 1) * d);
        let current = cost(&all);
        assert!(current.div_ceil(previous) <= daily);
        high = high.max(current);
        pair_bits = pair_bits.max(bits(previous) + bits(current));
        previous = current;
    }
    assert!(pair_bits + bits(daily) >= 2 * bits(high));
    high
}

// Exact integer budgets, no directed logs or real-valued ceilings.
fn fits(m: usize, d: usize, day: u128, limit: u128, greedy: bool) -> bool {
    let mut best = vec![0; m + 1];
    best[0] = 1;
    for u in 0..m {
        let credit = best[u];
        if credit == 0 {
            continue;
        }
        let mut last = None;
        for (v, slot) in best.iter_mut().enumerate().skip(u + 1) {
            let batch = factorial((v - u) * d);
            let open = factorial((v - 1) * d) / credit / day.pow((v - u - 1) as u32);
            let close = factorial(v * d) / credit / batch;
            if open.max(close) <= limit {
                last = Some((v, credit * batch));
                if !greedy {
                    *slot = (*slot).max(credit * batch);
                }
            }
        }
        if greedy && let Some((v, value)) = last {
            best[v] = value;
        }
    }
    best[m] > 0
}

pub fn verify() -> Value {
    let mut schedules = 0;
    let mut profiles = 0;
    let mut thresholds = 0;
    for d in 1..=6 {
        for m in 1..=(32 / d).min(10) {
            for width in 1..=d {
                let tiles = pieces(d, width);
                let day = tiles.iter().map(|&x| factorial(x)).product();
                let mut peaks = BTreeSet::new();
                for mask in 0..1 << (m - 1) {
                    let open = replay(mask, m, d, &tiles);
                    let closed = replay(mask | (1 << (m - 1)), m, d, &tiles);
                    assert!(closed <= open);
                    peaks.insert(closed);
                    schedules += 2;
                }
                let lowest = *peaks.first().unwrap();
                for budget in peaks.into_iter().chain([lowest - 1]) {
                    for greedy in [false, true] {
                        assert_eq!(fits(m, d, day, budget, greedy), budget >= lowest);
                    }
                    thresholds += 1;
                }
                profiles += 1;
            }
        }
    }
    json!({"class_profiles":counts(),"calendars":schedules,"workloads":profiles,
        "exact_budget_checks_per_solver":thresholds,"open_dominance":true})
}
