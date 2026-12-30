//! Independent counting of old-leaf permutations compatible with one
//! output transcript, including adaptive visible-subset selection.

use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
enum Selector {
    Fixed,
    Adaptive,
}

impl Selector {
    fn label(self) -> &'static str {
        match self {
            Self::Fixed => "fixed_visible_names",
            Self::Adaptive => "successors_of_earliest_distinct_leaves",
        }
    }
}

fn factorial(n: usize) -> u64 {
    (1..=n as u64).product()
}

fn permutations(n: usize) -> Vec<Vec<usize>> {
    fn go(perm: &mut Vec<usize>, left: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if left.is_empty() {
            out.push(perm.clone());
            return;
        }
        for i in 0..left.len() {
            let x = left.remove(i);
            perm.push(x);
            go(perm, left, out);
            perm.pop();
            left.insert(i, x);
        }
    }
    let mut out = Vec::new();
    go(&mut Vec::new(), &mut (0..n).collect(), &mut out);
    out
}

fn append_scope(perm: &[usize], b: usize, s: usize, selector: Selector, key: &mut Vec<usize>) {
    let n = perm.len();
    assert!(n.is_multiple_of(b - 1));
    let leaves = n / (b - 1);
    let mut pos = vec![0usize; n];
    for (i, &name) in perm.iter().enumerate() {
        pos[name] = i;
    }
    let mut names = Vec::new();
    for &item in perm {
        let leaf = match selector {
            Selector::Fixed => names.len(),
            Selector::Adaptive => (1 + item / (b - 1)) % leaves,
        };
        if !names.contains(&leaf) {
            names.push(leaf);
        }
        if names.len() == s {
            break;
        }
    }
    names.sort_unstable();
    assert_eq!(names.len(), s);
    let k = s * (b - 1);
    let targets: Vec<usize> = names
        .iter()
        .flat_map(|&v| v * (b - 1)..(v + 1) * (b - 1))
        .collect();
    let unique = targets.iter().collect::<std::collections::BTreeSet<_>>();
    assert_eq!(unique.len(), k, "revealed old ordinals must be distinct");
    for &v in &names {
        key.push(v);
    }
    for &target in &targets {
        key.push(target);
        key.push(pos[target]);
    }
}

fn walk(
    perms: &[Vec<usize>],
    b: usize,
    s: usize,
    selector: Selector,
    remaining: usize,
    key: &mut Vec<usize>,
    buckets: &mut BTreeMap<Vec<usize>, u64>,
) {
    if remaining == 0 {
        *buckets.entry(key.clone()).or_insert(0) += 1;
        return;
    }
    for perm in perms {
        let start = key.len();
        append_scope(perm, b, s, selector, key);
        walk(perms, b, s, selector, remaining - 1, key, buckets);
        key.truncate(start);
    }
}

fn run(n: usize, b: usize, s: usize, scopes: usize, selector: Selector) -> Value {
    let perms = permutations(n);
    let mut buckets = BTreeMap::new();
    walk(
        &perms,
        b,
        s,
        selector,
        scopes,
        &mut Vec::new(),
        &mut buckets,
    );
    let histories: u64 = buckets.values().sum();
    let expected = (perms.len() as u64).pow(scopes as u32);
    assert_eq!(histories, expected);
    let bound_scope = factorial(n - s * (b - 1));
    let bound = bound_scope.pow(scopes as u32);
    let max = *buckets.values().max().unwrap();
    let min = *buckets.values().min().unwrap();
    assert!(max <= bound, "transcript exceeded factorial bound");
    if matches!(selector, Selector::Fixed) {
        assert_eq!((min, max), (bound, bound));
    }
    let mut dist = BTreeMap::new();
    for &count in buckets.values() {
        *dist.entry(count).or_insert(0) += 1;
    }
    let distribution: Vec<Value> = dist
        .iter()
        .map(|(compatible, transcripts)| {
            json!({"compatible_permutations": compatible, "transcripts": transcripts})
        })
        .collect();
    json!({
        "scopes": scopes,
        "old_slots": n,
        "b": b,
        "s": s,
        "selector": selector.label(),
        "histories": histories,
        "distinct_transcripts": buckets.len(),
        "min_compatible": min,
        "max_compatible": max,
        "factorial_bound_per_scope": bound_scope,
        "factorial_bound_all_scopes": bound,
        "violations": buckets.values().filter(|&&v| v > bound).count(),
        "distribution": distribution
    })
}

pub fn verify() -> Value {
    let b = 2usize;
    let mut rows = Vec::new();
    for scopes in [1usize, 2] {
        let sizes: &[usize] = if scopes == 1 { &[4, 5] } else { &[4] };
        for &n in sizes {
            for s in [1usize, 2] {
                for selector in [Selector::Fixed, Selector::Adaptive] {
                    rows.push(run(n, b, s, scopes, selector));
                }
            }
        }
    }
    for s in 1..=3 {
        for selector in [Selector::Fixed, Selector::Adaptive] {
            rows.push(run(6, 3, s, 1, selector));
        }
    }
    let m = |n: usize, s: usize| factorial(n - s * (b - 1));
    let arithmetic = vec![
        json!({
            "old_slots": 6, "b": b, "s": 1, "scopes": 1,
            "remaining": 5, "bound_per_scope": m(6, 1)
        }),
        json!({
            "old_slots": 6, "b": b, "s": 2, "scopes": 1,
            "remaining": 4, "bound_per_scope": m(6, 2)
        }),
        json!({
            "old_slots": 6, "b": b, "s": 1, "scopes": 2,
            "remaining": 5, "bound_per_scope": m(6, 1),
            "bound_all_scopes": m(6, 1) * m(6, 1)
        }),
        json!({
            "old_slots": 6, "b": b, "s": 2, "scopes": 2,
            "remaining": 4, "bound_per_scope": m(6, 2),
            "bound_all_scopes": m(6, 2) * m(6, 2)
        }),
    ];
    json!({
        "model": "abstract_old_leaf_permutation_transcript_count",
        "old_slots_definition": "fixed global positions bijectively occupied by old leaf names",
        "rule": "a visible leaf reveals b-1 distinct exact old name-to-position pins; the transcript also names the visible leaves",
        "formula": "(old_slots - s*(b-1))! compatible permutations per scope per distinct transcript; independent scopes multiply",
        "capacities": [2, 3],
        "scope_cases": [1, 2],
        "small_enumeration": rows,
        "directed_arithmetic": arithmetic,
        "adaptivity": "adaptive selection is included because the output names which leaves stay visible; it can only shrink a transcript bucket",
        "caution": [
            "Covers only old leaf-name permutations compatible with the revealed ordinals and named visible subset.",
            "Does not include or charge a full old-page read, prebuilt transfer state, other information sources, metadata/search, or reuse of an audit or repair read.",
            "Finite enumeration fixes b=2 or 3, small old_slots and generated selectors; a counting bound, not a hardware or promotion claim."
        ]
    })
}
