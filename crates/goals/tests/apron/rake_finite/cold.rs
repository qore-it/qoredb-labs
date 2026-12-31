use crate::area;
use serde_json::{Value, json};

struct Model {
    m: usize,
    v: usize,
    states: usize,
    counts: Vec<Vec<usize>>,
    trans: Vec<Vec<(usize, usize)>>,
    powers: Vec<usize>,
}

impl Model {
    fn new(m: usize, v: usize, h: usize) -> Self {
        let base = v + 1;
        let states = base.pow(m as u32);
        let mut counts = Vec::with_capacity(states);
        let mut sums = Vec::with_capacity(states);
        for s in 0..states {
            let mut x = s;
            let mut row = vec![0usize; m];
            for slot in &mut row {
                *slot = x % base;
                x /= base;
            }
            sums.push(row.iter().sum::<usize>());
            counts.push(row);
        }
        let mut trans = vec![Vec::new(); states];
        for cur in 0..states {
            for post in 0..states {
                if sums[post] > h {
                    continue;
                }
                let mut ok = true;
                let mut cost = 0usize;
                for i in 0..m {
                    if counts[post][i] > counts[cur][i] {
                        ok = false;
                        break;
                    }
                    if counts[post][i] < counts[cur][i] {
                        cost += 1;
                    }
                }
                if ok {
                    trans[cur].push((post, cost));
                }
            }
        }
        let mut powers = vec![1usize; m];
        for i in 1..m {
            powers[i] = powers[i - 1] * base;
        }
        Self {
            m,
            v,
            states,
            counts,
            trans,
            powers,
        }
    }

    fn exact(&self, drain: bool) -> usize {
        let inf = usize::MAX / 4;
        let mut dp = vec![inf; self.states];
        dp[0] = 0;
        let total = self.m * self.v;
        for t in 0..total {
            let p = t % self.m;
            let last_drain = drain && t + 1 == total;
            let mut next = vec![inf; self.states];
            for s in 0..self.states {
                if dp[s] == inf {
                    continue;
                }
                assert!(self.counts[s][p] < self.v);
                let cur = s + self.powers[p];
                assert!(cur < self.states);
                for &(post, cost) in &self.trans[cur] {
                    if last_drain && post != 0 {
                        continue;
                    }
                    let nc = dp[s] + cost;
                    if nc < next[post] {
                        next[post] = nc;
                    }
                }
            }
            dp = next;
        }
        if drain {
            dp[0]
        } else {
            dp.into_iter().min().unwrap()
        }
    }
}

fn causal(m: usize, v: usize, h: usize, drain: bool, fullest: bool) -> usize {
    let mut counts = vec![0usize; m];
    let mut total = 0usize;
    let mut outputs = 0usize;
    for t in 0..m * v {
        let p = t % m;
        counts[p] += 1;
        total += 1;
        if total > h {
            if fullest {
                let mut pick = 0;
                for (i, &c) in counts.iter().enumerate() {
                    if c > counts[pick] {
                        pick = i;
                    }
                }
                outputs += 1;
                total -= counts[pick];
                counts[pick] = 0;
            } else {
                counts[p] -= 1;
                total -= 1;
                outputs += 1;
            }
        }
        assert!(total <= h);
        if drain && t + 1 == m * v {
            for c in &mut counts {
                if *c > 0 {
                    outputs += 1;
                    total -= *c;
                    *c = 0;
                }
            }
            assert_eq!(total, 0);
        }
    }
    outputs
}

fn partition_min(v: usize, q: u128, w: u128) -> u128 {
    let mut dp = vec![u128::MAX; v + 1];
    dp[0] = 0;
    for n in 1..=v {
        for k in 1..=n {
            let pairs = (k * (k - 1) / 2) as u128;
            let cand = dp[n - k] + q + w * pairs;
            dp[n] = dp[n].min(cand);
        }
    }
    dp[v]
}

#[derive(Default)]
struct Stats {
    cases: u64,
    drain_cases: u64,
    no_drain_cases: u64,
    floor_eq: u64,
    floor_gap: u64,
    floor_max_gap: u64,
    full_eq: u64,
    full_gap: u64,
    full_max_gap: u64,
    direct_eq: u64,
    direct_gap: u64,
    direct_max_gap: u64,
    impossible: u64,
    impossible_max: u64,
    boundary_checks: u64,
    boundary_tight: u64,
    boundary_max_slack: u64,
    ceil_checks: u64,
}

fn one(m: usize, v: usize, h: usize, drain: bool) -> Value {
    let model = Model::new(m, v, h);
    let opt = model.exact(drain);
    let floor = area::outputs((m * v) as u128, h as u128, m as u128, v as u128, drain) as usize;
    let full = causal(m, v, h, drain, true);
    let direct = causal(m, v, h, drain, false);
    json!({
        "m": m, "v": v, "h": h, "drain": drain,
        "opt": opt, "area_floor": floor,
        "fullest": full, "direct": direct,
        "can_finish_with_m_outputs": opt <= m,
    })
}

pub fn verify() -> Value {
    let mut st = Stats::default();
    let mut impossible = Vec::new();
    for m in 1..=3 {
        for v in 1..=4 {
            for h in 0..=5 {
                let model = Model::new(m, v, h);
                for drain in [false, true] {
                    let opt = model.exact(drain);
                    let floor =
                        area::outputs((m * v) as u128, h as u128, m as u128, v as u128, drain)
                            as usize;
                    let full = causal(m, v, h, drain, true);
                    let direct = causal(m, v, h, drain, false);
                    assert!(floor <= opt, "area floor above exact");
                    assert!(opt <= full && opt <= direct, "causal below exact");
                    st.cases += 1;
                    if drain {
                        st.drain_cases += 1;
                    } else {
                        st.no_drain_cases += 1;
                    }
                    if floor == opt {
                        st.floor_eq += 1;
                    } else {
                        st.floor_gap += 1;
                        st.floor_max_gap = st.floor_max_gap.max((opt - floor) as u64);
                    }
                    if full == opt {
                        st.full_eq += 1;
                    } else {
                        st.full_gap += 1;
                        st.full_max_gap = st.full_max_gap.max((full - opt) as u64);
                    }
                    if direct == opt {
                        st.direct_eq += 1;
                    } else {
                        st.direct_gap += 1;
                        st.direct_max_gap = st.direct_max_gap.max((direct - opt) as u64);
                    }
                    if drain && opt > m {
                        st.impossible += 1;
                        st.impossible_max = st.impossible_max.max((opt - m) as u64);
                        if impossible.len() < 4 {
                            impossible.push(json!({
                                "m": m, "v": v, "h": h, "drain": drain,
                                "opt": opt, "area_floor": floor,
                                "excess_over_m": opt - m,
                            }));
                        }
                    }
                    if drain {
                        for q in 1..=6u128 {
                            for w in 0..=12u128 {
                                let pmin = partition_min(v, q, w);
                                let lhs = (m as u128 * pmin) as i128
                                    - (w as i128) * (((v - 1) * h) as i128);
                                let rhs = (q as i128) * (opt as i128);
                                assert!(lhs <= rhs, "boundary-price violation");
                                if lhs == rhs {
                                    st.boundary_tight += 1;
                                }
                                st.boundary_max_slack =
                                    st.boundary_max_slack.max((rhs - lhs) as u64);
                                if lhs > 0 {
                                    let ceil = (lhs + q as i128 - 1) / q as i128;
                                    assert!(ceil <= opt as i128);
                                    st.ceil_checks += 1;
                                }
                                st.boundary_checks += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    let examples = vec![
        one(2, 2, 1, true),
        one(2, 2, 2, true),
        one(2, 2, 0, true),
        one(2, 2, 3, false),
        one(3, 2, 1, true),
        one(3, 2, 2, false),
    ];

    json!({
        "grid": {"m": [1, 3], "v": [1, 4], "h": [0, 5], "drain": [false, true]},
        "model": "cyclic M paths x v visits; arbitrary subset of a path's pending flushed per tick; post-arrival front <= H; group cap v",
        "cases": st.cases,
        "drain_cases": st.drain_cases,
        "no_drain_cases": st.no_drain_cases,
        "area_floor": {
            "equal": st.floor_eq, "gap": st.floor_gap, "max_gap": st.floor_max_gap,
        },
        "concrete_upper": {
            "fullest": {"equal": st.full_eq, "gap": st.full_gap, "max_gap": st.full_max_gap},
            "direct": {"equal": st.direct_eq, "gap": st.direct_gap, "max_gap": st.direct_max_gap},
        },
        "m_output_impossible": {
            "cases": st.impossible, "max_excess": st.impossible_max, "examples": impossible,
        },
        "boundary_price": {
            "formula": "M*min_partition sum(q+w*k*(k-1)/2) - w*(v-1)*H <= q*opt (drain)",
            "checks": st.boundary_checks, "tight": st.boundary_tight,
            "max_slack": st.boundary_max_slack, "ceil_checks": st.ceil_checks,
            "weights": {"q": [1, 6], "w": [0, 12]},
        },
        "examples": examples,
    })
}
