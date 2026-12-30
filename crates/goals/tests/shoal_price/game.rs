//! Exact adversarial max/min game for first-output pages with a bounded front.
//! Immediate placement assigns at arrival; deferred placement assigns on flush.

use serde_json::{Value, json};
use std::collections::HashMap;

fn combos(m: usize, d: usize) -> Vec<u8> {
    (1u16..(1u16 << m))
        .filter(|x| x.count_ones() as usize == d)
        .map(|x| x as u8)
        .collect()
}

fn code(v: &[u8]) -> u64 {
    v.iter()
        .enumerate()
        .fold(0, |a, (i, &c)| a | (u64::from(c) << (4 * i as u32)))
}

fn state_vectors(n: usize, h: usize) -> Vec<Vec<u8>> {
    fn rec(n: usize, pos: usize, rem: usize, cur: &mut Vec<u8>, out: &mut Vec<Vec<u8>>) {
        if pos + 1 == n {
            cur.push(rem as u8);
            out.push(cur.clone());
            cur.pop();
            return;
        }
        for k in 0..=rem {
            cur.push(k as u8);
            rec(n, pos + 1, rem - k, cur, out);
            cur.pop();
        }
    }
    let mut out = Vec::new();
    let mut cur = Vec::with_capacity(n);
    for total in 0..=h {
        rec(n, 0, total, &mut cur, &mut out);
    }
    out
}

fn inter_of(masks: &[u8], mut s: usize) -> u8 {
    let mut inter = u8::MAX;
    while s != 0 {
        let i = s.trailing_zeros() as usize;
        inter &= masks[i];
        s &= s - 1;
    }
    inter
}

// Minimum groups of at most b names, each group sharing one legal shard.
fn cover(masks: &[u8], b: usize, rebuild: bool) -> (usize, Vec<(usize, usize)>) {
    let n = masks.len();
    if n == 0 {
        return (0, Vec::new());
    }
    let full = 1usize << n;
    let mut valid = vec![false; full];
    for (s, v) in valid.iter_mut().enumerate().skip(1) {
        *v = s.count_ones() as usize <= b && inter_of(masks, s) != 0;
    }
    let mut dp = vec![usize::MAX; full];
    dp[0] = 0;
    for mask in 1..full {
        let first = mask & mask.wrapping_neg();
        let mut sub = mask;
        while sub != 0 {
            if sub & first != 0 && valid[sub] {
                dp[mask] = dp[mask].min(dp[mask ^ sub] + 1);
            }
            sub = (sub - 1) & mask;
        }
    }
    let mut plan = Vec::new();
    if rebuild {
        let mut mask = full - 1;
        while mask != 0 {
            let first = mask & mask.wrapping_neg();
            let mut sub = mask;
            while !(sub & first != 0 && valid[sub] && dp[mask ^ sub] + 1 == dp[mask]) {
                sub = (sub - 1) & mask;
            }
            let inter = inter_of(masks, sub);
            let shard = inter.trailing_zeros() as usize;
            plan.push((shard, sub.count_ones() as usize));
            mask ^= sub;
        }
    }
    (dp[full - 1], plan)
}

struct Model {
    types: Vec<u8>,
    states: Vec<u64>,
    counts: Vec<Vec<u8>>,
    pindex: HashMap<u64, usize>,
    trans: Vec<Vec<(usize, usize)>>,
    empty: usize,
}

fn enum_keep<F: FnMut(&[u8]) -> usize>(
    p: &[u8],
    h: usize,
    state: (usize, usize),
    cur: &mut Vec<u8>,
    index: &HashMap<u64, usize>,
    cost: &mut F,
    out: &mut Vec<(usize, usize)>,
) {
    let (pos, sum) = state;
    if pos == p.len() {
        let j = index[&code(cur)];
        let rem: Vec<u8> = p.iter().zip(cur.iter()).map(|(&a, &b)| a - b).collect();
        out.push((j, cost(&rem)));
        return;
    }
    for k in 0..=p[pos] {
        if sum + usize::from(k) > h {
            break;
        }
        cur.push(k);
        enum_keep(p, h, (pos + 1, sum + usize::from(k)), cur, index, cost, out);
        cur.pop();
    }
}

fn build_model(types: Vec<u8>, n: usize, h: usize, mut cost: impl FnMut(&[u8]) -> usize) -> Model {
    let counts = state_vectors(n, h);
    let states: Vec<u64> = counts.iter().map(|v| code(v)).collect();
    let index: HashMap<u64, usize> = states.iter().enumerate().map(|(i, &c)| (c, i)).collect();
    let empty = index[&0];
    let pcounts = state_vectors(n, h + 1);
    let pindex: HashMap<u64, usize> = pcounts
        .iter()
        .enumerate()
        .map(|(i, v)| (code(v), i))
        .collect();
    let trans = pcounts
        .iter()
        .map(|p| {
            let mut out = Vec::new();
            let mut cur = Vec::with_capacity(n);
            enum_keep(p, h, (0, 0), &mut cur, &index, &mut cost, &mut out);
            out
        })
        .collect();
    Model {
        types,
        states,
        counts,
        pindex,
        trans,
        empty,
    }
}

#[derive(Default)]
struct Stats {
    cases: u64,
    formula_bad: u64, // inputs, assigns, preimages
    imm: [u64; 3],
    def: [u64; 2], // inputs, preimages
    def_below: u64,
    max_benefit: u64,
    def_bad: u64,
}

fn layer_b(model: &Model, prev: &[usize]) -> (Vec<usize>, u64) {
    let mut edges = 0;
    let bval = model
        .trans
        .iter()
        .map(|tr| {
            edges += tr.len() as u64;
            tr.iter().map(|&(j, c)| c + prev[j]).min().unwrap()
        })
        .collect();
    (bval, edges)
}

fn solve(
    model: &Model,
    tmax: usize,
    stats: &mut Stats,
    keep: bool,
    immediate: bool,
) -> (Vec<usize>, Option<Vec<Vec<usize>>>) {
    let mut prev = vec![0usize; model.states.len()];
    let mut vals = vec![0usize];
    let mut layers = keep.then(|| vec![prev.clone()]);
    for _ in 0..tmax {
        let (bval, edges) = layer_b(model, &prev);
        stats.imm[2] += u64::from(immediate) * edges;
        stats.def[1] += u64::from(!immediate) * edges;
        let mut next = vec![0usize; model.states.len()];
        for (si, &sc) in model.states.iter().enumerate() {
            let mut worst = 0usize;
            for (ti, &mask) in model.types.iter().enumerate() {
                let mut best = usize::MAX;
                let mut bits = mask;
                while immediate && bits != 0 {
                    let s = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let pi = model.pindex[&(sc + (1u64 << (4 * s)))];
                    best = best.min(bval[pi]);
                    stats.imm[1] += 1;
                }
                if immediate {
                    worst = worst.max(best);
                    stats.imm[0] += 1;
                } else {
                    let pi = model.pindex[&(sc + (1u64 << (4 * ti)))];
                    worst = worst.max(bval[pi]);
                    stats.def[0] += 1;
                }
            }
            next[si] = worst;
        }
        vals.push(next[model.empty]);
        prev = next;
        if let Some(l) = &mut layers {
            l.push(prev.clone());
        }
    }
    (vals, layers)
}

fn imm_formula(t: usize, h: usize, m: usize, d: usize, b: usize) -> usize {
    let k = b.min(1 + h / (m - d + 1));
    t.saturating_sub(h).div_ceil(k)
}

fn def_batches(m: usize, d: usize, h: usize, b: usize) -> (usize, usize) {
    let lo = b.min(1 + d * h / (m - d + 1));
    let hi = b.min((d * (h + 1)).div_ceil(m));
    (lo, hi)
}

fn model(m: usize, d: usize, h: usize, b: usize, immediate: bool) -> Model {
    let types = combos(m, d);
    if immediate {
        build_model(types, m, h, |rem| {
            rem.iter()
                .map(|&r| {
                    if r == 0 {
                        0
                    } else {
                        usize::from(r).div_ceil(b)
                    }
                })
                .sum()
        })
    } else {
        let masks = types.clone();
        let mut cache: HashMap<u64, usize> = HashMap::new();
        build_model(types, masks.len(), h, |rem| {
            let key = code(rem);
            if let Some(&v) = cache.get(&key) {
                return v;
            }
            let list: Vec<u8> = rem
                .iter()
                .enumerate()
                .flat_map(|(i, &c)| std::iter::repeat_n(masks[i], usize::from(c)))
                .collect();
            let v = cover(&list, b, false).0;
            cache.insert(key, v);
            v
        })
    }
}

fn play(m: usize, d: usize, h: usize, b: usize, t: usize, immediate: bool) -> Value {
    let model = model(m, d, h, b, immediate);
    let mut stats = Stats::default();
    let (vals, layers) = solve(&model, t, &mut stats, true, immediate);
    let layers = layers.unwrap();
    let mut state = model.empty;
    let mut steps = Vec::new();
    let mut total = 0usize;
    for r in (1..=t).rev() {
        let prev = &layers[r - 1];
        let (bval, _) = layer_b(&model, prev);
        let sc = model.states[state];
        let (pi, mask, chosen) = if immediate {
            let mut mask = 0u8;
            let mut picked = usize::MIN;
            for &a in &model.types {
                let mut best = usize::MAX;
                let mut bits = a;
                while bits != 0 {
                    let s = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let pi = model.pindex[&(sc + (1u64 << (4 * s)))];
                    best = best.min(bval[pi]);
                }
                if mask == 0 || best > picked {
                    mask = a;
                    picked = best;
                }
            }
            let mut assigned = 0usize;
            let mut best = usize::MAX;
            let mut bits = mask;
            while bits != 0 {
                let s = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let pi = model.pindex[&(sc + (1u64 << (4 * s)))];
                if bval[pi] < best {
                    best = bval[pi];
                    assigned = s;
                }
            }
            (
                model.pindex[&(sc + (1u64 << (4 * assigned)))],
                mask,
                assigned,
            )
        } else {
            let mut a = 0usize;
            let mut picked = usize::MIN;
            for idx in 0..model.types.len() {
                let pi = model.pindex[&(sc + (1u64 << (4 * idx)))];
                if a == 0 || bval[pi] > picked {
                    picked = bval[pi];
                    a = idx;
                }
            }
            (model.pindex[&(sc + (1u64 << (4 * a)))], model.types[a], a)
        };
        let mut next = 0usize;
        let mut cost = 0usize;
        let mut best = usize::MAX;
        for &(j, c) in &model.trans[pi] {
            if c + prev[j] < best {
                best = c + prev[j];
                cost = c;
                next = j;
            }
        }
        let mut c2 = model.counts[state].clone();
        c2[chosen] += 1;
        let post = &model.counts[next];
        let groups: Vec<Value> = if immediate {
            let mut groups = Vec::new();
            for (s, (&old, &new)) in c2.iter().zip(post).enumerate() {
                let mut left = usize::from(old - new);
                while left > 0 {
                    let take = left.min(b);
                    groups.push(json!([s, take]));
                    left -= take;
                }
            }
            assert_eq!(groups.len(), cost);
            groups
        } else {
            let mut removed = Vec::new();
            for (i, (&x, &y)) in c2.iter().zip(post).enumerate() {
                for _ in 0..usize::from(x - y) {
                    removed.push(model.types[i]);
                }
            }
            let (groups_n, plan) = cover(&removed, b, true);
            assert_eq!(groups_n, cost);
            plan.iter().map(|&(s, n)| json!([s, n])).collect()
        };
        total += cost;
        let held: usize = post.iter().map(|&x| usize::from(x)).sum();
        let input: Vec<usize> = (0..m).filter(|&s| mask & (1 << s) != 0).collect();
        if immediate {
            steps.push(json!([input, chosen, groups, held]));
        } else {
            steps.push(json!([input, groups, held]));
        }
        state = next;
    }
    assert_eq!(total, vals[t]);
    if immediate {
        json!({"mode": "immediate", "m": m, "d": d, "h": h, "b": b, "t": t,
            "value": vals[t], "formula": imm_formula(t, h, m, d, b), "steps": steps})
    } else {
        let (blo, bhi) = def_batches(m, d, h, b);
        let left = t.saturating_sub(h);
        json!({"mode": "deferred", "m": m, "d": d, "h": h, "b": b, "t": t,
            "value": vals[t], "lower": left.div_ceil(blo), "upper": left.div_ceil(bhi),
            "steps": steps})
    }
}

pub fn verify() -> Value {
    let mut stats = Stats::default();
    let mut params = 0u64;
    let mut benefit: Option<(usize, usize, usize, usize, usize)> = None;
    for d in 1..=3usize {
        let m_hi = if d == 1 { 4 } else { 5 };
        for m in d..=m_hi {
            for h in 0..=3 {
                for b in 1..=3 {
                    params += 1;
                    let tmax = 8;
                    let imm = model(m, d, h, b, true);
                    let (iv, _) = solve(&imm, tmax, &mut stats, false, true);
                    let def = model(m, d, h, b, false);
                    let (dv, _) = solve(&def, tmax, &mut stats, false, false);
                    let (blo, bhi) = def_batches(m, d, h, b);
                    for t in 1..=tmax {
                        stats.cases += 1;
                        stats.formula_bad += u64::from(iv[t] != imm_formula(t, h, m, d, b));
                        let left = t.saturating_sub(h);
                        let lo = left.div_ceil(blo);
                        let hi = left.div_ceil(bhi);
                        stats.def_bad += u64::from(dv[t] < lo) + u64::from(dv[t] > hi);
                        assert!(dv[t] <= iv[t], "deferred exceeded immediate");
                        if dv[t] < iv[t] {
                            stats.def_below += 1;
                            stats.max_benefit = stats.max_benefit.max((iv[t] - dv[t]) as u64);
                            if benefit.is_none() {
                                benefit = Some((m, d, h, b, t));
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(stats.formula_bad, 0, "immediate formula differs from game");
    assert_eq!(stats.def_bad, 0, "deferred outside batch bounds");
    let mut witnesses = Vec::new();
    if let Some((m, d, h, b, t)) = benefit {
        witnesses.push(json!({"immediate": play(m, d, h, b, t, true),
            "deferred": play(m, d, h, b, t, false)}));
    }
    json!({
        "bounds": {"d": [1, 3], "m": "d..4 for d=1, d..5 for d=2,3", "h": [0, 3], "b": [1, 3], "t": [1, 8]},
        "params": params,
        "counts": {
            "cases": stats.cases,
            "immediate_formula_bad": stats.formula_bad,
            "deferred_below": stats.def_below,
            "deferred_max_benefit": stats.max_benefit,
            "deferred_bad": stats.def_bad,
            "immediate_work": stats.imm,
            "deferred_work": stats.def,
        },
        "witnesses": witnesses,
    })
}
