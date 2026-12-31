use super::{Bounds, Estimate};
use std::collections::{BTreeMap, BTreeSet};

const PAID: u64 = 89;
const PAGE: u64 = 4096;

type Observation = (Vec<u64>, Vec<(u64, u64)>);
type History = Vec<Observation>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct BState {
    base: u64,
    age: u8,
}

#[derive(Clone)]
struct Path {
    states: BTreeMap<u64, Option<BState>>,
    cold: u64,
    free: u64,
}

fn bfetch(state: BState) -> u64 {
    if state.age == 0 {
        state.base
    } else {
        state.base + PAID
    }
}

fn start_paths() -> Vec<Path> {
    vec![Path {
        states: BTreeMap::new(),
        cold: 0,
        free: 0,
    }]
}

fn retained_paths(feasible: &BTreeMap<u64, BTreeSet<BState>>) -> Vec<Path> {
    let mut paths = start_paths();
    for (&pair, states) in feasible {
        let mut next = Vec::new();
        for path in &paths {
            for &state in states {
                let mut branch = path.clone();
                branch.states.insert(pair, Some(state));
                next.push(branch);
            }
        }
        paths = next;
    }
    paths
}

fn brute_interval(
    history: &History,
    mut paths: Vec<Path>,
) -> (u64, u64, BTreeMap<u64, BTreeSet<BState>>) {
    for (reads, writes) in history {
        let unique: BTreeSet<u64> = reads.iter().copied().collect();
        for path in &mut paths {
            for &pair in &unique {
                if let Some(state) = path.states.get(&pair).copied().flatten() {
                    path.cold += bfetch(state);
                }
            }
        }
        for &(pair, len) in writes {
            let mut next = Vec::new();
            for path in paths {
                let current = path.states.get(&pair).copied().flatten();
                let full = BState {
                    base: len + 1,
                    age: 0,
                };
                let full_cost = 2 * (len + 1);
                let mut options = vec![(full, full_cost)];
                if let Some(state) = current
                    && state.age < 3
                {
                    options.push((
                        BState {
                            base: state.base,
                            age: state.age + 1,
                        },
                        2 * PAID,
                    ));
                }
                for (new_state, cost) in options {
                    let mut branch = path.clone();
                    branch.states.insert(pair, Some(new_state));
                    branch.cold += cost;
                    branch.free += cost;
                    next.push(branch);
                }
            }
            paths = next;
        }
    }
    let cold = paths.iter().map(|path| path.cold).min().unwrap_or(0);
    let free = paths.iter().map(|path| path.free).min().unwrap_or(0);
    let mut feasible: BTreeMap<u64, BTreeSet<BState>> = BTreeMap::new();
    for path in &paths {
        for (&pair, &state) in &path.states {
            if let Some(state) = state {
                feasible.entry(pair).or_default().insert(state);
            }
        }
    }
    (cold, free, feasible)
}

fn observe_all(bounds: &mut Bounds, history: &History) {
    for (reads, writes) in history {
        bounds.observe(reads, writes);
    }
}

#[test]
fn pair_bounds_match_exhaustive_brute() {
    let lengths = [10u64, 70, 89, 400];
    for &a in &lengths {
        for &b in &lengths {
            for &c in &lengths {
                for &d in &lengths {
                    let history: History = vec![
                        (vec![0, 0], vec![(0, a)]),
                        (vec![0, 0, 0], vec![]),
                        (vec![0], vec![(0, b)]),
                        (vec![0, 0], vec![(0, c)]),
                        (vec![0, 0, 0], vec![(0, d)]),
                    ];
                    let mut bounds = Bounds::default();
                    observe_all(&mut bounds, &history);
                    let estimate = bounds.finish();
                    let (cold, free, _) = brute_interval(&history, start_paths());
                    assert_eq!((estimate.cold, estimate.free), (cold, free), "{history:?}");
                }
            }
        }
    }
}

#[test]
fn pair_growth_and_duplicate_reads_match_brute() {
    let history: History = vec![
        (vec![0, 0], vec![(0, 50)]),
        (vec![0, 1, 1], vec![(0, 500), (1, 80)]),
        (vec![1, 0], vec![]),
        (vec![0, 1, 1], vec![(0, 120)]),
        (vec![0, 1, 2], vec![]),
        (vec![0, 0, 1], vec![(1, 700)]),
        (vec![0, 1], vec![(0, 900), (1, 100), (2, 60)]),
    ];
    let mut bounds = Bounds::default();
    observe_all(&mut bounds, &history);
    let estimate = bounds.finish();
    let (cold, free, _) = brute_interval(&history, start_paths());
    assert_eq!((estimate.cold, estimate.free), (cold, free));
}

#[test]
fn pair_phase_reset_keeps_every_option_at_zero_cost() {
    let phase1: History = vec![(vec![], vec![(0, 99)]), (vec![0, 0], vec![(0, 149)])];
    let phase2: History = vec![
        (vec![0, 0], vec![]),
        (vec![0], vec![]),
        (vec![0, 0, 0], vec![]),
        (vec![0], vec![]),
    ];
    let phase3: History = vec![(vec![0], vec![(0, 50)])];
    let mut bounds = Bounds::default();

    observe_all(&mut bounds, &phase1);
    let first = bounds.finish();
    let (cold1, free1, feasible1) = brute_interval(&phase1, start_paths());
    assert_eq!((first.cold, first.free), (cold1, free1));

    observe_all(&mut bounds, &phase2);
    let second = bounds.finish();
    let (cold2, free2, feasible2) = brute_interval(&phase2, retained_paths(&feasible1));
    assert_eq!((second.cold, second.free), (cold2, free2));
    assert_eq!((cold2, free2), (600, 0));
    assert_eq!((second.drained, second.open, second.pending), (0, 0, 0));

    observe_all(&mut bounds, &phase3);
    let third = bounds.finish();
    let (cold3, free3, _) = brute_interval(&phase3, retained_paths(&feasible2));
    assert_eq!((third.cold, third.free), (cold3, free3));
}

fn brute_round(group: &[BTreeMap<u64, u64>]) -> u64 {
    let mut seen = BTreeSet::new();
    let mut sum = 0u64;
    for written in group.iter().rev() {
        for (&pair, &len) in written {
            if seen.insert(pair) {
                sum += len;
            }
        }
    }
    sum.div_ceil(PAGE) * PAGE * 2
}

fn brute_drained(pubs: &[BTreeMap<u64, u64>]) -> u64 {
    if pubs.is_empty() {
        return 0;
    }
    let mut best = brute_round(&pubs[..1]) + brute_drained(&pubs[1..]);
    if pubs.len() >= 2 {
        best = best.min(brute_round(&pubs[..2]) + brute_drained(&pubs[2..]));
    }
    best
}

fn brute_checkpoint(pubs: &[BTreeMap<u64, u64>]) -> (u64, u64, u64) {
    let drained = brute_drained(pubs);
    let mut open = drained;
    let mut pending = 0u64;
    for trailing in 1..=2usize.min(pubs.len()) {
        let cost = brute_drained(&pubs[..pubs.len() - trailing]);
        if cost < open {
            open = cost;
            pending = trailing as u64;
        }
    }
    (drained, open, pending)
}

fn to_pubs(history: &[Vec<(u64, u64)>]) -> Vec<BTreeMap<u64, u64>> {
    history
        .iter()
        .map(|writes| writes.iter().copied().collect())
        .collect()
}

fn check_checkpoint(prefix: &[Vec<(u64, u64)>]) {
    let mut bounds = Bounds::default();
    bounds.observe(&[], &[]);
    for writes in prefix {
        let reads: Vec<u64> = writes.iter().map(|&(pair, _)| pair).collect();
        bounds.observe(&reads, writes);
        bounds.observe(&[reads[0], reads[0]], &[]);
    }
    let estimate = bounds.finish();
    let (drained, open, pending) = brute_checkpoint(&to_pubs(prefix));
    assert_eq!(
        (estimate.drained, estimate.open, estimate.pending),
        (drained, open, pending),
        "{prefix:?}"
    );
}

const PATTERNS: &[&[(u64, u64)]] = &[
    &[(0, 100)],
    &[(0, 200), (1, 50)],
    &[(1, 300), (0, 150)],
    &[(2, 80)],
    &[(0, 101), (2, 4000)],
];

fn walk_checkpoint(prefix: &mut Vec<Vec<(u64, u64)>>) {
    if !prefix.is_empty() {
        check_checkpoint(prefix);
    }
    if prefix.len() == 4 {
        return;
    }
    for &pattern in PATTERNS {
        prefix.push(pattern.to_vec());
        walk_checkpoint(prefix);
        prefix.pop();
    }
}

#[test]
fn checkpoint_matches_exhaustive_brute() {
    walk_checkpoint(&mut Vec::new());
}

#[test]
fn checkpoint_phase_reset_and_empty_finish() {
    let first: Vec<Vec<(u64, u64)>> =
        vec![vec![(0, 100)], vec![(0, 200), (1, 50)], vec![(0, 4000)]];
    let second: Vec<Vec<(u64, u64)>> = vec![vec![(1, 4000)], vec![(1, 10)]];
    let mut bounds = Bounds::default();
    for writes in &first {
        bounds.observe(&[], writes);
    }
    let one = bounds.finish();
    let expected_one = brute_checkpoint(&to_pubs(&first));
    assert_eq!((one.drained, one.open, one.pending), expected_one);

    for writes in &second {
        bounds.observe(&[], writes);
    }
    let two = bounds.finish();
    let expected_two = brute_checkpoint(&to_pubs(&second));
    assert_eq!((two.drained, two.open, two.pending), expected_two);
    assert_eq!((two.drained, two.open, two.pending), (8192, 0, 2));
    assert_eq!(bounds.finish(), Estimate::default());
}
