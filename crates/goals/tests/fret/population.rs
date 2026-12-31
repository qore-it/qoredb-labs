//! Split the weekly *working leaves* among owners, not the arrivals.
//! Only one working leaf in each scope can have a short last visit.
use super::{WEEK, spacing};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub h: u32,
    pub b: u128,
    pub d: u128,
}

impl Geometry {
    pub fn suffix(self) -> u128 {
        u128::from(128 - self.h).div_ceil(8)
    }
    pub fn groups(self) -> u128 {
        1u128 << self.h
    }
    fn space(self) -> u128 {
        u128::MAX >> self.h
    }
}

#[derive(Clone, Copy, Default)]
pub struct Scope {
    pub active: u128,
    pub singletons: u128,
    pub leaves: u128,
    pub seed: u128,
    pub exact_bits: u128,
    pub paired_bits: u128,
}

impl Scope {
    fn report(self, g: Geometry) -> Value {
        let unused = g.groups() - self.active - self.singletons;
        json!({"active":self.active,"singletons":self.singletons,"empty":unused.to_string(),
            "leaves":self.leaves,"seed":self.seed,"minimum_bits":self.exact_bits.div_ceil(TICKS),
            "paired_bits":self.paired_bits.div_ceil(TICKS)})
    }
}

// Dedicate disjoint intervals to the informative cuts; reserve even
// the full final group for variable coordinates and the future gaps.
pub const TICKS: u128 = 1 << 16;
const ONE: u128 = 1 << 61;

// Repeated squaring emits fractional bits. Always round down:
// the represented mantissa never exceeds the real one. Even
// a lost carry cannot overstate the information requirement.
fn lower(x: u128) -> u128 {
    let power = x.ilog2();
    let mut mantissa = if power > 61 {
        x >> (power - 61)
    } else {
        x << (61 - power)
    };
    let mut answer = u128::from(power);
    for _ in 0..16 {
        assert!((ONE..2 * ONE).contains(&mantissa));
        mantissa = mantissa * mantissa / ONE;
        let carry = mantissa >= 2 * ONE;
        if carry {
            mantissa /= 2;
        }
        answer = 2 * answer + u128::from(carry);
    }
    assert!((u128::from(power) * TICKS..u128::from(power + 1) * TICKS).contains(&answer));
    answer
}

pub fn arithmetic() -> Value {
    let mut verified = 0;
    for x in 2..=255u128 {
        for k in 1..=16 {
            let exact = u128::from(x.pow(k).ilog2());
            let bound = lower(x) * u128::from(k) / TICKS;
            assert!(bound <= exact && bound + 1 >= exact);
            verified += 1;
        }
    }
    for shift in 0..128 {
        assert_eq!(lower(1u128 << shift), TICKS * shift);
    }
    json!({"powers_checked":verified,"shifts_checked":128,"ticks_per_bit":TICKS})
}

fn bits(room: u128, sites: u128, factor: u128) -> u128 {
    if sites == 0 {
        return 0;
    }
    let choices = room / (sites * factor);
    assert!(choices >= 2);
    assert!(sites * factor * choices <= room);
    sites * lower(choices)
}

fn start(g: Geometry, k: u128) -> u128 {
    // k working openings plus one earlier opening. The first
    // follows seed leaf one, each of the others adds 2d-1 seeds.
    g.b * (1 + (2 * g.d - 1) * k) + k + 1
}

fn region(g: Geometry, k: u128, extra: u128) -> Scope {
    let Geometry { b, d, .. } = g;
    let n = start(g, k) + extra;
    let openings = k + 1 + extra / (b * d + 1);
    let full = (n - openings) / b;
    let min = 1 + d * (openings - 1) + (d - 1) * k;
    assert!(full >= min && b * (min + d) + openings + 1 > n);
    assert!(openings > k && n - b * full - openings < b);
    let l = full + openings;
    let future = k * (b - 1);
    assert!(g.space() >= (n + future) * 4 * b);
    let room = g.space() - n - future;
    Scope {
        active: 1,
        singletons: 0,
        leaves: l,
        seed: full,
        exact_bits: bits(room, l - 1, 1),
        paired_bits: bits(room, full - 1, 2),
    }
}

// Equal-shape owner runs: (multiplicity, full seeds, openings).
pub type Runs = [(u128, u128, u128); 3];

fn owners(g: Geometry, n: u128, k: u128, a: u128, s: u128) -> (Scope, Runs) {
    let spare = n - s - a * start(g, 0) - k * (start(g, 1) - start(g, 0));
    let mut out = Scope {
        singletons: s,
        leaves: s,
        ..Scope::default()
    };
    // Give both remainders to the lowest numbered active owners.
    let mut cuts = [0, k % a, spare % a, a];
    cuts.sort_unstable();
    let mut prior = 0;
    let mut work = 0;
    let mut runs = [(0, 0, 0); 3];
    for (run, pair) in runs.iter_mut().zip(cuts.windows(2)) {
        let (i, count) = (pair[0], pair[1] - pair[0]);
        if count == 0 {
            continue;
        }
        let w = k / a + u128::from(i < k % a);
        let e = spare / a + u128::from(i < spare % a);
        let row = region(g, w, e);
        *run = (count, row.seed, row.leaves - row.seed);
        out.active += count;
        out.leaves += count * row.leaves;
        out.seed += count * row.seed;
        out.paired_bits += count * row.paired_bits;
        out.exact_bits += count * row.exact_bits;
        prior += count * (start(g, w) + e);
        work += count * w;
    }
    assert_eq!((prior + s, work, out.active), (n, k, a));
    assert!(out.active + s <= g.groups() && out.exact_bits >= out.paired_bits);
    (out, runs)
}

#[derive(Clone, Copy, Default)]
struct Envelope {
    stock: Scope,
    exact: Scope,
    paired: Scope,
    cases: u128,
}

pub fn distributions(g: Geometry, n: u128, t: u128, mut visit: impl FnMut(Scope, Runs)) {
    let k = t.div_ceil(g.b - 1);
    let reserve = k * (start(g, 1) - start(g, 0));
    let limit = k.min(g.groups()).min((n - reserve) / start(g, 0));
    assert!(limit > 0);
    let mut a = 1;
    loop {
        let max = (g.groups() - a)
            .min(n / 2)
            .min(n - reserve - a * start(g, 0));
        let mut prev = None;
        for s in [0, max.min(n / 4), max] {
            if prev == Some(s) {
                continue;
            }
            prev = Some(s);
            let (r, runs) = owners(g, n, k, a, s);
            visit(r, runs);
        }
        if a == limit {
            break;
        }
        a = (a * 2).min(limit);
    }
}

fn envelope(g: Geometry, n: u128, t: u128) -> Envelope {
    let mut best = Envelope::default();
    distributions(g, n, t, |r, _| {
        if (r.leaves, r.exact_bits) > (best.stock.leaves, best.stock.exact_bits) {
            best.stock = r;
        }
        if (r.exact_bits, r.leaves) > (best.exact.exact_bits, best.exact.leaves) {
            best.exact = r;
        }
        if (r.paired_bits, r.leaves) > (best.paired.paired_bits, best.paired.leaves) {
            best.paired = r;
        }
        best.cases += 1;
    });
    best
}

#[derive(Clone, Copy)]
pub struct Panel {
    pub g: Geometry,
    pub stock: u128,
    pub maximum: u128,
    pub exact: u128,
    pub paired: u128,
    pub cohorts: u128,
    pub last: [u128; 2],
    scopes: [Envelope; 2],
}

impl Panel {
    pub fn new(n: u128, g: Geometry) -> Self {
        assert!(n.is_multiple_of(1801) && WEEK.is_multiple_of(1801));
        assert!(n + WEEK < 1 << 48);
        let mix = [1351, 450];
        let t = mix.map(|q| WEEK / 1801 * q);
        let scopes = std::array::from_fn(|i| envelope(g, n / 1801 * mix[i], t[i]));
        let stock = scopes.iter().map(|r| r.stock.leaves).sum();
        let exact = scopes
            .iter()
            .map(|r| r.exact.exact_bits)
            .sum::<u128>()
            .div_ceil(8 * TICKS);
        let paired = scopes
            .iter()
            .map(|r| r.paired.paired_bits)
            .sum::<u128>()
            .div_ceil(8 * TICKS);
        let maximum = mix
            .into_iter()
            .map(|q| {
                let members = n / 1801 * q;
                let p = g.groups().min(members);
                let large = members - p + 1;
                assert!(large <= g.space());
                p - 1 + spacing::most(large, g.b, g.d)
            })
            .sum();
        let cohorts = t.iter().map(|x| x.div_ceil(g.b - 1)).sum();
        let last = t.map(|x| 1 + (x - 1) % (g.b - 1));
        assert_eq!((cohorts - 2) * (g.b - 1) + last[0] + last[1], WEEK);
        assert!(stock <= maximum && stock * g.b >= n && exact >= paired);
        if g.h == 0 {
            let control = spacing::Burst::new(n, g.b, g.d);
            assert_eq!(
                (maximum, stock, cohorts, last),
                (control.maximum, control.stock, control.groups, control.last)
            );
        }
        Self {
            g,
            stock,
            maximum,
            exact,
            paired,
            cohorts,
            last,
            scopes,
        }
    }

    pub fn scenarios(self) -> u128 {
        self.scopes[0].cases * self.scopes[1].cases
    }

    pub fn report(self) -> Value {
        let g = self.g;
        let witness = |choose: fn(&Envelope) -> Scope| {
            let rows = self.scopes.map(|e| choose(&e));
            json!({"scopes":rows.map(|r|r.report(g)),"leaves":rows[0].leaves+rows[1].leaves,
                "exact_bytes":(rows[0].exact_bits+rows[1].exact_bits).div_ceil(8*TICKS),
                "paired_bytes":(rows[0].paired_bits+rows[1].paired_bits).div_ceil(8*TICKS)})
        };
        json!({"prefix_bits":g.h,"capacity":g.b,"radius":g.d,
            "max_leaves_without_burst":self.maximum,"working":self.cohorts,
            "last_visits":self.last,"distributions":self.scenarios(),
            "max_stock_case":witness(|e|e.stock),"max_minimum_case":witness(|e|e.exact),
            "max_paired_case":witness(|e|e.paired)})
    }
}

pub fn grid(n: u128) -> Vec<Panel> {
    let mut out = Vec::with_capacity(65 * 61 * 6);
    for h in 0..=64 {
        for b in 4..=64 {
            for d in 1..=6 {
                out.push(Panel::new(n, Geometry { h, b, d }));
            }
        }
    }
    out
}

pub fn pin(rows: &[Panel]) -> String {
    let mut data = vec![];
    for r in rows {
        let Geometry { h, b, d } = r.g;
        for v in [
            u128::from(h),
            b,
            d,
            r.stock,
            r.maximum,
            r.exact,
            r.paired,
            r.cohorts,
            r.last[0],
            r.last[1],
            r.scenarios(),
        ] {
            data.extend_from_slice(&v.to_le_bytes());
        }
    }
    qoredb_goals::canonical::sha256_hex(&data)
}
