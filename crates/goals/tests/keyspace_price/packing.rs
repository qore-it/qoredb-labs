//! Give every policy the same free routes, read inputs and reuse of
//! unchanged pages. Names are bits in key order, not arrival order.
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Keys = u16;
type Layout = Vec<Keys>;

fn bits(set: Keys) -> impl Iterator<Item = Keys> {
    (0..Keys::BITS)
        .map(|i| 1 << i)
        .filter(move |x| x & set != 0)
}

fn subsets(set: Keys) -> impl Iterator<Item = Keys> {
    std::iter::successors(Some(set), move |&s| s.checked_sub(1).map(|v| v & set))
}

fn layouts(keys: Keys) -> Vec<Layout> {
    if keys == 0 {
        return vec![vec![]];
    }
    let mut page = 0;
    let mut result = vec![];
    for key in bits(keys).take(4) {
        page |= key;
        for mut rest in layouts(keys ^ page) {
            rest.insert(0, page);
            result.push(rest);
        }
    }
    result
}

fn writes(old: &[Keys], new: &[Keys]) -> usize {
    new.iter().filter(|p| !old.contains(p)).count()
}

fn members(pages: &[Keys]) -> Keys {
    pages.iter().fold(0, |a, b| a | b)
}

// Each batch is due at the next boundary. No cost-free leftovers
// after boundary three. Histories with the same selected pages and
// cut have the same pending keys and future choices.
fn optimum(start: &Layout, waves: [Keys; 3], menu: &[Vec<Layout>]) -> usize {
    let mut states = BTreeMap::from([(start, 0)]);
    let mut due = members(start);
    for (i, next) in waves.into_iter().enumerate() {
        let mut costs = BTreeMap::new();
        for extra in subsets(next).filter(|&s| i < 2 || s == next) {
            for new in &menu[(due | extra) as usize] {
                let value = states
                    .iter()
                    .map(|(old, c)| c + writes(old, new))
                    .min()
                    .unwrap();
                costs.insert(new, value);
            }
        }
        states = costs;
        due |= next;
    }
    *states.values().min().unwrap()
}

// Independent slow control. Assign each key its earliest or latest
// flush, then enumerate all separator positions at all three cuts.
fn cuts(keys: Keys) -> Vec<Layout> {
    let last = bits(keys).last().unwrap();
    subsets(keys ^ last)
        .filter_map(|ends| {
            let mut pages = vec![];
            let mut here = 0;
            for name in bits(keys) {
                here |= name;
                if (ends | last) & name != 0 {
                    if here.count_ones() > 4 {
                        return None;
                    }
                    pages.push(here);
                    here = 0;
                }
            }
            Some(pages)
        })
        .collect()
}

fn brute(old: Keys, [a, b, c]: [Keys; 3]) -> usize {
    let mut min = usize::MAX;
    let all = cuts(old | a | b | c);
    for now in subsets(a) {
        let first = cuts(old | now);
        for then in subsets(b) {
            for mid in cuts(old | a | then) {
                for x in &first {
                    for y in &all {
                        let reused = usize::from(x.contains(&old))
                            + x.iter().filter(|p| mid.contains(p)).count()
                            + mid.iter().filter(|p| y.contains(p)).count();
                        min = min.min(x.len() + mid.len() + y.len() - reused);
                    }
                }
            }
        }
    }
    min
}

fn repack(keys: Keys) -> Layout {
    bits(keys)
        .collect::<Vec<_>>()
        .chunks(4)
        .map(members)
        .collect()
}

fn local(old: &[Keys], incoming: Keys) -> Layout {
    let mut parts = old.to_vec();
    for name in bits(incoming) {
        let i = old.partition_point(|&p| p < name).min(old.len() - 1);
        parts[i] |= name;
    }
    let mut result = vec![];
    for mut page in parts {
        if page.count_ones() > 4 {
            let left = bits(page)
                .take(page.count_ones() as usize / 2)
                .fold(0, |a, b| a | b);
            result.push(left);
            page ^= left;
        }
        result.push(page);
    }
    result
}

fn online(start: &Layout, waves: [Keys; 3], menu: &[Vec<Layout>], choice: usize) -> usize {
    let [a, b, c] = waves;
    let mut selected = start.clone();
    let mut cost = 0;
    let schedule = match choice {
        3 => [0, a | b, c],
        4 => [a, 0, b | c],
        _ => waves,
    };
    for wave in schedule {
        if wave == 0 {
            continue;
        }
        let new = members(&selected) | wave;
        let possible = &menu[new as usize];
        let next = match choice {
            0 => local(&selected, wave),
            1 => repack(new),
            _ => possible
                .iter()
                .min_by_key(|l| (writes(&selected, l), l.len()))
                .unwrap()
                .clone(),
        };
        assert!(possible.contains(&next));
        cost += writes(&selected, &next);
        selected = next;
    }
    cost
}

// Renumber observed ranks after a wave. No decision sees the actual
// future gaps. This comparison gives the causal policy the wave sizes
// and the uniform distribution over all interleavings.
fn expand(layout: &[Keys], available: Keys) -> Layout {
    let mut out = vec![0; layout.len()];
    for (i, rank) in bits(available).enumerate() {
        for (old, new) in layout.iter().zip(&mut out) {
            if old & (1 << i) != 0 {
                *new |= rank;
            }
        }
    }
    out
}

fn causal(menu: &[Vec<Layout>], n: u32, w: u32, last: u32) -> usize {
    let full = (1 << n) - 1;
    let two = (1 << (n - last)) - 1;
    let one = (1 << (n - last - w)) - 1;
    let insertions = |keys, size| {
        subsets(keys)
            .filter(move |s| s.count_ones() == size)
            .collect::<Vec<_>>()
    };
    let cs = insertions(full, last);
    let bs = insertions(two, w);
    let mut remaining = BTreeMap::new();
    let mut total = 0;
    for a in insertions(one, w) {
        let old = one ^ a;
        let options =
            |due: Keys, next: Keys| subsets(next).flat_map(move |s| &menu[(due | s) as usize]);
        let first_cost = |x: &Layout| {
            let mut cost = writes(&[old], x) * bs.len() * cs.len();
            for &b in &bs {
                let carried = expand(x, two ^ b);
                let second_cost = |mid: &Layout| {
                    let last_sum = remaining.entry(mid.clone()).or_insert_with(|| {
                        cs.iter()
                            .map(|&c| {
                                let prior = expand(mid, full ^ c);
                                menu[full as usize]
                                    .iter()
                                    .map(|end| writes(&prior, end))
                                    .min()
                                    .unwrap()
                            })
                            .sum::<usize>()
                    });
                    writes(&carried, mid) * cs.len() + *last_sum
                };
                cost += options(two ^ b, b).map(second_cost).min().unwrap();
            }
            cost
        };
        total += options(old, a).map(first_cost).min().unwrap();
    }
    total
}

fn compare_one(n: u32, width: u32, final_width: u32) -> Value {
    let full = (1 << n) - 1;
    let menu = (0..=full).map(layouts).collect::<Vec<_>>();
    let mut totals = [0; 5];
    let mut hindsight = 0;
    let mut better = 0;
    let mut runs = 0;
    let mut example = None;
    let mut best_per_trace = 0;
    for c in subsets(full).filter(|s| s.count_ones() == final_width) {
        for b in subsets(full ^ c).filter(|s| s.count_ones() == width) {
            for a in subsets(full ^ c ^ b).filter(|s| s.count_ones() == width) {
                let old = full ^ a ^ b ^ c;
                let start = vec![old];
                let waves = [a, b, c];
                let opt = optimum(&start, waves, &menu);
                if n == 6 {
                    assert_eq!(opt, brute(old, waves));
                }
                let costs: [usize; 5] = std::array::from_fn(|i| online(&start, waves, &menu, i));
                let best = *costs.iter().min().unwrap();
                assert!(opt <= best);
                if opt < best {
                    better += 1;
                    example.get_or_insert_with(|| {
                        json!({"old":old,"waves":waves,
                        "rules":costs,"optimum":opt})
                    });
                }
                for (v, cost) in totals.iter_mut().zip(costs) {
                    *v += cost;
                }
                best_per_trace += best;
                hindsight += opt;
                runs += 1;
            }
        }
    }
    let best_causal = causal(&menu, n, width, final_width);
    assert!(hindsight <= best_causal && best_causal <= *totals.iter().min().unwrap());
    json!({"names":n,"schedules":runs,"independent_checks":if n==6 {runs}else{0},
        "best_rank_causal":best_causal,
        "rule_writes":totals,"per_trace_best_rule":best_per_trace,"optimum":hindsight,
        "strict_improvements":better,"witness":example})
}

pub fn compare() -> Value {
    let small = compare_one(6, 1, 2);
    let main = compare_one(8, 2, 2);
    assert_eq!(small["schedules"], 180); // 6! / (2! 1! 1! 2!)
    assert_eq!(main["schedules"], 2520);
    assert_eq!(main["optimum"], 7362);
    assert_eq!(main["best_rank_causal"], 7398);
    assert_eq!(main["strict_improvements"], 44);
    json!({"rules":["local","whole","greedy","merge_12","merge_23"],"small":small,"main":main})
}
