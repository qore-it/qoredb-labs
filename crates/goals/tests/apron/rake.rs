//! Dual certificates for mandatory path publications under a shared hot cap.
use super::{DAY, WEEK, area};
use serde_json::{Value, json};

const UNIT: i128 = 1_000_000_000;

// A flush may take all pending offers for the same path at no extra
// unit charge. Hence a shortest partition suffices, including a
// terminal uncharged group when final deferral is permitted.
fn solve(w: &[i128], drain: bool) -> (i128, Vec<i128>) {
    let v = w.len();
    let mut dp = vec![0; v + 1];
    let mut prior = vec![0; v + 1];
    for end in 1..=v {
        let (mut wait, mut slope) = (0, 0);
        let mut best = i128::MAX;
        for start in (0..end).rev() {
            let value = dp[start] + UNIT + wait;
            if value < best {
                best = value;
                prior[end] = start;
            }
            if start > 0 {
                slope += w[start - 1];
                wait += slope;
            }
        }
        dp[end] = best;
    }
    let mut at = v;
    let mut price = dp[v];
    let mut age = vec![0; v];
    if !drain {
        let (mut wait, mut slope) = (0, 0);
        for i in (0..v).rev() {
            slope += w[i];
            wait += slope;
            if dp[i] + wait < price {
                at = i;
                price = dp[i] + wait;
            }
        }
        for (j, x) in age[at..].iter_mut().enumerate() {
            *x = (j + 1) as i128;
        }
    }
    let mut units = 0;
    while at > 0 {
        let prev = prior[at];
        for (j, x) in age[prev..at - 1].iter_mut().enumerate() {
            *x = (j + 1) as i128;
        }
        units += 1;
        at = prev;
    }
    let cost: i128 = w.iter().zip(&age).map(|(p, a)| p * a).sum();
    assert_eq!(price, UNIT * units + cost);
    (price, age)
}

#[derive(Clone)]
struct Certificate {
    weights: Vec<i128>,
    score: i128,
    paths: i128,
    cap: i128,
    drain: bool,
}

impl Certificate {
    fn new(v: usize, m: u128, h: u128, drain: bool) -> Self {
        let mut c = Self {
            weights: vec![0; v],
            score: -1,
            paths: m as i128,
            cap: h as i128,
            drain,
        };
        let k = 1 + (2 * h / m.max(1)) as i128;
        let mut w = vec![2 * UNIT / (k * (k + 1)); v];
        if drain {
            w[v - 1] = 0;
        }
        let passes = if v <= 10 || v == 28 { 2048 } else { 128 };
        for i in 0..passes {
            let (price, age) = solve(&w, drain);
            let score = c.paths * price - c.cap * w.iter().sum::<i128>();
            if score > c.score {
                c.score = score;
                c.weights.clone_from(&w);
            }
            // Candidate generator only. The lower bound depends solely
            // on verifying the final nonnegative integer prices.
            let den = c.paths * k * k * k * (1 + i / 8);
            for (value, height) in w.iter_mut().zip(age) {
                let delta = UNIT * (height * c.paths - c.cap) / den;
                *value = (*value + delta).max(0);
            }
        }
        c
    }

    fn bound(&self) -> u128 {
        assert!(self.weights.iter().all(|&p| p >= 0));
        // Independent forward recurrence; charge each occupied
        // boundary, not the area inferred from the chosen solution.
        let n = self.weights.len();
        let mut dist = vec![i128::MAX; n + 1];
        dist[0] = 0;
        let mut free = i128::MAX;
        for i in 0..n {
            let mut cost = dist[i];
            for j in i..n {
                dist[j + 1] = dist[j + 1].min(cost + UNIT);
                cost += (j - i + 1) as i128 * self.weights[j];
            }
            if !self.drain {
                free = free.min(cost);
            }
        }
        let score = dist[n].min(free) * self.paths - self.cap * self.weights.iter().sum::<i128>();
        assert_eq!(score, self.score);
        let result = (score.max(0) as u128).div_ceil(UNIT as u128);
        assert!(
            result as i128 * UNIT >= score && (result == 0 || (result as i128 - 1) * UNIT < score)
        );
        result
    }
}

// Cycle through phases in path order. At a cut, complete cycles in
// the processed and unprocessed prefixes have a bounded sum of ages.
fn stagger(v: u128, m: u128, h: u128) -> (u128, u128, u128) {
    let mut best = (v * m, 1, 0);
    for len in 1..=v {
        let peak = (m * (len - 1)).div_ceil(2) + 2 * (len - 1) * (len - 1);
        if peak > h {
            continue;
        }
        let mut count = 0;
        for phase in 0..len {
            let paths = m / len + u128::from(phase < m % len);
            count += paths * (1 + (v - 1 + phase) / len);
        }
        if count < best.0 {
            best = (count, len, peak);
        }
    }
    best
}

pub struct Bill {
    pub visits: u128,
    pub paths: u128,
    pub offers: u128,
    pub groups: u128,
    pub hot: u128,
    pub upper: u128,
    pub report: Value,
}

pub fn budget(v: u128) -> Bill {
    let m = (WEEK / 1801 / v) * 1801;
    let offers = m * v;
    assert!(offers <= WEEK && WEEK - offers < 1801 * v && m > 0);
    let d = Certificate::new(v as usize, m, DAY, true);
    let h = Certificate::new(v as usize, m, DAY, false);
    let drain = d.bound();
    let partial = h.bound();
    let old = area::outputs(offers, DAY, m, v, true);
    let old_hot = area::outputs(offers, DAY, m, v, false);
    let groups = old.max(drain).max(m);
    let hot = old_hot.max(partial);
    let (upper, period, peak) = stagger(v, m, DAY);
    let direct = m * v.div_ceil(1 + DAY / m);
    let upper = upper.min(direct);
    assert!(groups >= hot && groups <= upper && upper <= offers);
    let report = json!({"v":v,"paths":m,"offers":offers,"unmatched":WEEK-offers,
        "old":old,"old_hot":old_hot,"phase":drain,"phase_hot":partial,
        "drain":groups,"hot":hot,"stagger_period":period,"stagger_peak_ceiling":peak,
        "synchronous":direct,"upper":upper,"drain_prices":d.weights,"hot_prices":h.weights});
    Bill {
        visits: v,
        paths: m,
        offers,
        groups,
        hot,
        upper,
        report,
    }
}

pub fn grid() -> (Vec<Bill>, Value) {
    let rows = (3..=63).map(budget).collect::<Vec<_>>();
    let mut cases = 0;
    let mut tighter = 0;
    for v in 2..=8 {
        for drain in [true, false] {
            let c = Certificate::new(v, 17, 11, drain);
            let (value, _) = solve(&c.weights, drain);
            let mut best = i128::MAX;
            for mask in 0..(1 << v) {
                if drain && mask & (1 << (v - 1)) == 0 {
                    continue;
                }
                let mut cost = 0;
                let mut age = 0;
                for (i, &price) in c.weights.iter().enumerate() {
                    if mask & (1 << i) != 0 {
                        age = 0;
                        cost += UNIT;
                    } else {
                        age += 1;
                        cost += age * price;
                    }
                }
                best = best.min(cost);
                cases += 1;
            }
            assert_eq!(value, best);
            if c.bound() > area::outputs(v as u128 * 17, 11, 17, v as u128, drain) {
                tighter += 1;
            }
        }
    }
    let stronger = rows
        .iter()
        .filter(|r| r.report["phase"].as_u64().unwrap() > r.report["old"].as_u64().unwrap())
        .count();
    let proof = rows.iter().map(|r| &r.report).collect::<Vec<_>>();
    let value = json!({"unit":UNIT,"partition_checks":cases,"small_stronger":tighter,
        "scale_stronger":stronger,"certificates":proof});
    (rows, value)
}
