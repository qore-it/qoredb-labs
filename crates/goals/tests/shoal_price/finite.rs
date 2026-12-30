//! Exact finite controls for cyclic shard arrivals and a bounded front.
//! Every printed number comes from the exhaustive dynamic program here.

use super::area;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

const MAX_T: usize = 10;
const MAX_H: usize = 4;
const MAX_M: usize = 4;
const MAX_B: usize = 4;

fn pairs(n: u64) -> u64 {
    n * n.saturating_sub(1) / 2
}

fn available(t: usize, h: usize, drain: bool) -> usize {
    (0..t.saturating_sub(usize::from(drain)))
        .map(|i| (i + 1).min(h))
        .sum()
}

fn floor(t: usize, h: usize, m: usize, b: usize, drain: bool) -> usize {
    area::outputs(t as u128, h as u128, m as u128, b as u128, drain) as usize
}

fn cyclic(t: usize, m: usize) -> Vec<usize> {
    (0..t).map(|i| i % m).collect()
}

fn clustered(t: usize, m: usize, run: usize) -> Vec<usize> {
    (0..t).map(|i| (i / run) % m).collect()
}

fn skew(t: usize, m: usize) -> Vec<usize> {
    (0..t)
        .map(|i| if i % 6 == 5 { 1 + (i / 6) % (m - 1) } else { 0 })
        .collect()
}

// tick, shard, entries in this output, name-ticks those entries waited.
struct Group(usize, usize, usize, u64);

type Costs = BTreeMap<Vec<u8>, usize>;
type Layer = BTreeMap<Vec<u8>, (usize, Vec<u8>)>;

struct Plan {
    outputs: usize,
    groups: Vec<Group>,
    group_wait: u64,
    pending_wait: u64,
    area: u64,
    withheld: usize,
    empty_mid: usize,
    full_ticks: usize,
}

#[derive(Clone, Copy)]
enum Rule {
    Fullest,
    Direct,
}

#[derive(Default)]
struct Counts {
    cases: u64,
    floor: [u64; 3],
    full: [u64; 3],
    direct: [u64; 3],
}

impl Counts {
    fn add(&mut self, exact: usize, floor: Option<usize>, full: usize, direct: usize) {
        self.cases += 1;
        if let Some(f) = floor {
            assert!(f <= exact, "floor above exact");
            if f == exact {
                self.floor[0] += 1;
            } else {
                self.floor[1] += 1;
                self.floor[2] = self.floor[2].max((exact - f) as u64);
            }
        }
        for (slot, v) in [(&mut self.full, full), (&mut self.direct, direct)] {
            assert!(exact <= v, "causal below optimum");
            if exact == v {
                slot[0] += 1;
            } else {
                slot[1] += 1;
                slot[2] = slot[2].max((v - exact) as u64);
            }
        }
    }

    fn value(&self) -> Value {
        let one = |a: [u64; 3]| json!({"equal": a[0], "gap": a[1], "max_gap": a[2]});
        json!({"cases": self.cases, "floor": one(self.floor),
            "fullest": one(self.full), "direct": one(self.direct)})
    }
}

fn post_states(c2: &[u8], h: usize, b: usize, final_drain: bool) -> Vec<(Vec<u8>, usize)> {
    let mut out = vec![(vec![0u8; c2.len()], 0usize)];
    for (pos, &c) in c2.iter().enumerate() {
        let mut next = Vec::new();
        let limit = if final_drain { 0 } else { usize::from(c) };
        for (prefix, cost) in &out {
            let base: usize = prefix.iter().map(|&x| usize::from(x)).sum();
            for keep in 0..=limit {
                if base + keep > h {
                    break;
                }
                let mut n = prefix.clone();
                n[pos] = keep as u8;
                let rem = usize::from(c) - keep;
                let add = if rem == 0 { 0 } else { rem.div_ceil(b) };
                next.push((n, *cost + add));
            }
        }
        out = next;
    }
    out
}

fn min_outputs(shards: &[usize], m: usize, h: usize, b: usize, drain: bool) -> usize {
    let mut states: Costs = BTreeMap::new();
    states.insert(vec![0; m], 0);
    for (i, &s) in shards.iter().enumerate() {
        let final_drain = drain && i + 1 == shards.len();
        let mut next: Costs = BTreeMap::new();
        for (state, cost) in &states {
            let mut c2 = state.clone();
            c2[s] += 1;
            for (post, add) in post_states(&c2, h, b, final_drain) {
                let nc = *cost + add;
                let e = next.entry(post).or_insert(usize::MAX);
                *e = (*e).min(nc);
            }
        }
        states = next;
    }
    if drain {
        states.get(&vec![0; m]).copied().unwrap()
    } else {
        states.values().copied().min().unwrap()
    }
}

fn witness(shards: &[usize], m: usize, h: usize, b: usize, drain: bool) -> Plan {
    let mut layer: Layer = BTreeMap::new();
    layer.insert(vec![0; m], (0, vec![0; m]));
    let mut layers: Vec<Layer> = Vec::new();
    for (i, &s) in shards.iter().enumerate() {
        let final_drain = drain && i + 1 == shards.len();
        let mut next: Layer = BTreeMap::new();
        for (state, (cost, _)) in &layer {
            let mut c2 = state.clone();
            c2[s] += 1;
            for (post, add) in post_states(&c2, h, b, final_drain) {
                let nc = *cost + add;
                if next.get(&post).is_none_or(|(old, _)| nc < *old) {
                    next.insert(post, (nc, state.clone()));
                }
            }
        }
        layers.push(next.clone());
        layer = next;
    }
    let mut best = vec![0; m];
    let mut best_cost = usize::MAX;
    let mut best_front = 0usize;
    for (state, (cost, _)) in &layer {
        let front = state.iter().map(|&x| usize::from(x)).sum::<usize>();
        if *cost < best_cost || (*cost == best_cost && front > best_front) {
            best_cost = *cost;
            best_front = front;
            best = state.clone();
        }
    }
    let mut posts = vec![vec![0u8; m]; shards.len()];
    let mut cur = best;
    for i in (0..shards.len()).rev() {
        posts[i] = cur.clone();
        cur = layers[i][&cur].1.clone();
    }
    let mut queues = vec![VecDeque::new(); m];
    let mut groups: Vec<Group> = Vec::new();
    let mut area = 0u64;
    let mut empty_mid = 0usize;
    let mut full_ticks = 0usize;
    let mut prev = vec![0u8; m];
    for (i, &s) in shards.iter().enumerate() {
        let tick = i + 1;
        queues[s].push_back(tick);
        let mut c2 = prev.clone();
        c2[s] += 1;
        for (sh, &keep) in posts[i].iter().enumerate() {
            let removed = usize::from(c2[sh] - keep);
            if removed == 0 {
                continue;
            }
            let members: Vec<usize> = (0..removed)
                .map(|_| queues[sh].pop_front().unwrap())
                .collect();
            for chunk in members.chunks(b) {
                let wait = chunk.iter().map(|&a| (tick - a) as u64).sum::<u64>();
                groups.push(Group(tick, sh, chunk.len(), wait));
            }
        }
        let front = posts[i].iter().map(|&x| usize::from(x)).sum::<usize>();
        assert_eq!(front, queues.iter().map(VecDeque::len).sum::<usize>());
        assert!(front <= h);
        area += front as u64;
        full_ticks += usize::from(front == h);
        if front == 0 && i + 1 < shards.len() {
            empty_mid += 1;
        }
        prev = posts[i].clone();
    }
    let pending: Vec<usize> = queues.iter().flat_map(|q| q.iter().copied()).collect();
    let withheld = pending.len();
    let t = shards.len();
    let pending_wait: u64 = pending.iter().map(|&a| (t + 1 - a) as u64).sum::<u64>();
    let group_wait: u64 = groups.iter().map(|g| g.3).sum::<u64>();
    assert_eq!(area, group_wait + pending_wait);
    assert_eq!(groups.len(), best_cost);
    assert_eq!(groups.len(), min_outputs(shards, m, h, b, drain));
    assert!(withheld <= h);
    if drain {
        assert_eq!(withheld, 0);
    }
    Plan {
        outputs: groups.len(),
        groups,
        group_wait,
        pending_wait,
        area,
        withheld,
        empty_mid,
        full_ticks,
    }
}

fn causal(shards: &[usize], m: usize, h: usize, b: usize, drain: bool, rule: Rule) -> usize {
    let mut counts = vec![0usize; m];
    let mut total = 0usize;
    let mut outputs = 0usize;
    for (i, &s) in shards.iter().enumerate() {
        counts[s] += 1;
        total += 1;
        match rule {
            Rule::Fullest => {
                while total > h {
                    let mut pick = 0usize;
                    for (sh, &count) in counts.iter().enumerate() {
                        if count > counts[pick] {
                            pick = sh;
                        }
                    }
                    let take = counts[pick].min(b);
                    assert!(take > 0);
                    counts[pick] -= take;
                    total -= take;
                    outputs += 1;
                }
            }
            Rule::Direct => {
                if total > h {
                    assert!(counts[s] > 0);
                    counts[s] -= 1;
                    total -= 1;
                    outputs += 1;
                }
            }
        }
        assert!(total <= h);
        if drain && i + 1 == shards.len() {
            for count in &mut counts {
                while *count > 0 {
                    let take = (*count).min(b);
                    *count -= take;
                    total -= take;
                    outputs += 1;
                }
            }
        }
    }
    assert!(!drain || total == 0);
    outputs
}

fn ex(name: &str, sh: &[usize], c: (usize, usize, usize, bool), fl: Option<usize>) -> Value {
    let (m, h, b, drain) = c;
    let plan = witness(sh, m, h, b, drain);
    let full = causal(sh, m, h, b, drain, Rule::Fullest);
    let direct = causal(sh, m, h, b, drain, Rule::Direct);
    let groups: Vec<Value> = plan
        .groups
        .iter()
        .map(|g| json!([g.0, g.1, g.2, g.3]))
        .collect();
    json!({"name": name, "shards": sh, "m": m, "h": h, "b": b, "drain": drain,
        "offline": plan.outputs, "floor": fl, "fullest": full, "direct": direct,
        "area": plan.area, "group_wait": plan.group_wait, "pending_wait": plan.pending_wait,
        "withheld": plan.withheld, "empty_mid": plan.empty_mid, "full_ticks": plan.full_ticks,
        "groups": groups})
}

fn sweep(schedules: &[(Vec<usize>, usize)], h0: usize, h1: usize) -> Counts {
    let mut c = Counts::default();
    for (sh, m) in schedules {
        for h in h0..=h1 {
            for b in 1..=3 {
                for drain in [false, true] {
                    let exact = min_outputs(sh, *m, h, b, drain);
                    let full = causal(sh, *m, h, b, drain, Rule::Fullest);
                    let direct = causal(sh, *m, h, b, drain, Rule::Direct);
                    c.add(exact, None, full, direct);
                }
            }
        }
    }
    c
}

pub fn verify() -> Value {
    let mut cyc = Counts::default();
    let mut group_checks = 0u64;
    let mut pending_checks = 0u64;
    let mut plan_checks = 0u64;
    let mut exhausted_cases = 0u64;
    let mut empty_mid_cases = 0u64;
    let mut withheld_cases = 0u64;
    let mut withheld_eq_h = 0u64;
    let mut max_withheld = 0usize;
    for t in 1..=MAX_T {
        for h in 0..=MAX_H {
            for m in 1..=MAX_M {
                let shards = cyclic(t, m);
                for b in 1..=MAX_B {
                    for drain in [false, true] {
                        let exact = min_outputs(&shards, m, h, b, drain);
                        let fl = floor(t, h, m, b, drain);
                        let full = causal(&shards, m, h, b, drain, Rule::Fullest);
                        let direct = causal(&shards, m, h, b, drain, Rule::Direct);
                        cyc.add(exact, Some(fl), full, direct);
                        let plan = witness(&shards, m, h, b, drain);
                        assert_eq!(plan.outputs, exact);
                        for g in &plan.groups {
                            assert!(g.2 <= b && g.3 >= m as u64 * pairs(g.2 as u64));
                            group_checks += 1;
                        }
                        assert!(plan.pending_wait >= pairs(plan.withheld as u64 + 1));
                        pending_checks += 1;
                        assert!(plan.area <= (h * t) as u64);
                        assert!(plan.area <= available(t, h, drain) as u64);
                        assert_eq!(plan.area, plan.group_wait + plan.pending_wait);
                        plan_checks += 1;
                        exhausted_cases += u64::from(plan.full_ticks > 0);
                        empty_mid_cases += u64::from(plan.empty_mid > 0);
                        withheld_cases += u64::from(!drain && plan.withheld > 0);
                        max_withheld = max_withheld.max(plan.withheld);
                        withheld_eq_h += u64::from(!drain && h > 0 && plan.withheld == h);
                        if drain {
                            assert_eq!(plan.withheld, 0);
                        }
                    }
                }
            }
        }
    }

    let mut cl_sched = Vec::new();
    for t in 4..=9 {
        for m in 2..=3 {
            for run in 2..=3 {
                cl_sched.push((clustered(t, m, run), m));
            }
        }
    }
    let clustered_counts = sweep(&cl_sched, 1, 3);
    let mut sk_sched = Vec::new();
    for t in 4..=9 {
        for m in 2..=3 {
            sk_sched.push((skew(t, m), m));
        }
    }
    let skew_counts = sweep(&sk_sched, 1, 3);
    let mut ex_sched = Vec::new();
    for m in 2usize..=3 {
        let tmax = if m == 2 { 7 } else { 5 };
        for t in 1..=tmax {
            for code in 0..m.pow(t as u32) {
                let mut x = code;
                let mut sh = vec![0usize; t];
                for slot in sh.iter_mut().rev() {
                    *slot = x % m;
                    x /= m;
                }
                ex_sched.push((sh, m));
            }
        }
    }
    let schedules = ex_sched.len() as u64;
    let exhaustive = sweep(&ex_sched, 0, 3);

    let examples = vec![
        ex(
            "cyclic_gap_withheld",
            &cyclic(5, 2),
            (2, 1, 2, false),
            Some(floor(5, 1, 2, 2, false)),
        ),
        ex(
            "cyclic_gap_full_drain",
            &cyclic(5, 2),
            (2, 1, 2, true),
            Some(floor(5, 1, 2, 2, true)),
        ),
        ex(
            "cyclic_exhausted_front",
            &cyclic(4, 2),
            (2, 1, 2, true),
            Some(floor(4, 1, 2, 2, true)),
        ),
        ex(
            "clustered_blocks",
            &clustered(6, 2, 3),
            (2, 2, 2, false),
            None,
        ),
        ex("skew_hot", &skew(8, 3), (3, 2, 2, false), None),
        ex(
            "allowed_final_h_withheld",
            &[0, 1, 0],
            (2, 2, 2, false),
            None,
        ),
    ];

    json!({
        "bounds": {
            "cyclic": {"t_max": MAX_T, "h_max": MAX_H, "shards_max": MAX_M, "slots_max": MAX_B},
            "clustered": {"t": [4, 9], "shards": [2, 3], "run": [2, 3], "h": [1, 3], "slots": [1, 3]},
            "skew": {"t": [4, 9], "shards": [2, 3], "h": [1, 3], "slots": [1, 3]},
            "exhaustive": {"t_max": {"2": 7, "3": 5}, "h_max": 3, "slots_max": 3, "drain": [false, true]},
        },
        "cyclic": cyc.value(),
        "clustered": clustered_counts.value(),
        "skew": skew_counts.value(),
        "exhaustive": {"schedules": schedules, "counts": exhaustive.value()},
        "checks": {
            "action_accounting": plan_checks,
            "area_bounds": plan_checks,
            "group_wait_bounds": group_checks,
            "pending_wait_bounds": pending_checks,
            "violations": 0,
            "exhausted_cases": exhausted_cases,
            "empty_mid_cases": empty_mid_cases,
            "withheld_cases": withheld_cases,
            "withheld_eq_h_cases": withheld_eq_h,
            "max_withheld": max_withheld,
        },
        "examples": examples,
    })
}
