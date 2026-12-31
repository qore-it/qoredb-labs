//! Vary the owners' global order without changing any local insertion.
use super::{
    WEEK,
    logs::{self, SCALE},
    population::{self, Panel, Runs, Scope, TICKS},
};
use serde_json::{Value, json};

pub const RAM: u128 = 2_048_000_000_000;

struct Counts(Vec<(i128, i128)>, u128);
impl Counts {
    fn new() -> Self {
        let mut fact = vec![(0, 0)];
        for i in 1..=4096 {
            let (l, h) = logs::ln(i);
            let (lo, hi) = *fact.last().unwrap();
            fact.push((lo + l, hi + h));
        }
        Self(fact, logs::ln(2).1 as u128)
    }
    fn factorial(&self, n: u128) -> (i128, i128) {
        if n < self.0.len() as u128 {
            return self.0[n as usize];
        }
        let (l, h) = logs::ln(n);
        let x = n as i128;
        let offset = (x - 1) * SCALE as i128;
        (l * x - offset, h * (x + 1) - offset)
    }

    // Lower endpoint in the same 1/65536-bit units as Fret.
    fn ticks(&self, x: i128) -> u128 {
        (x.max(0) as u128) * TICKS / self.1
    }
    fn shuffle(&self, r: Scope, runs: Runs) -> Advice {
        let positions = r.leaves - r.active - r.singletons;
        let mut denominator = 0;
        let mut layers = 0;
        let mut check = 0;
        for (copies, seed, openings) in runs {
            if copies == 0 {
                continue;
            }
            let k = seed - 1 + openings;
            check += copies * k;
            denominator += copies as i128 * self.factorial(k).1;
            layers += k as i128 * self.factorial(copies).0;
        }
        assert_eq!(positions, check);
        let shuffle = self.ticks(self.factorial(positions).0 - denominator);
        let layered = self.ticks(layers);
        // Both constructions are valid even when intervals overlap.
        let extra = shuffle.max(layered);
        assert!(extra <= 48 * TICKS * positions);
        Advice {
            bits: r.exact_bits + extra,
            cut: r.exact_bits,
            layer: layered,
            order: shuffle,
            slots: positions,
            owners: r.active,
            singles: r.singletons,
            leaves: r.leaves,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Advice {
    bits: u128,
    cut: u128,
    order: u128,
    layer: u128,
    slots: u128,
    owners: u128,
    singles: u128,
    leaves: u128,
}

fn bytes(x: u128) -> u128 {
    x.div_ceil(8 * TICKS)
}

pub fn factorial_check(owners: &[usize], choices: usize) {
    let c = Counts::new();
    let n = owners.iter().sum::<usize>() as u128;
    let bound = c.ticks(
        c.factorial(n).0
            - owners
                .iter()
                .map(|&k| c.factorial(k as u128).1)
                .sum::<i128>(),
    );
    let direct = c.ticks(logs::ln(choices as u128).0);
    assert!(bound.abs_diff(direct) <= 1);
    assert_eq!(bound / TICKS, u128::from(choices.ilog2()));
}

impl Advice {
    fn report(self) -> Value {
        json!({"active":self.owners,"singletons":self.singles,"leaves":self.leaves,
            "noninitial":self.slots,"cuts_bits":self.cut.div_ceil(TICKS),
            "ordinal_bits":self.order.div_ceil(TICKS),"layer_bits":self.layer.div_ceil(TICKS),
            "joint_bits":self.bits.div_ceil(TICKS)})
    }
}

#[derive(Clone, Copy)]
pub struct Row {
    pub frame: Panel,
    pub immediate: u128,
    pub literal: u128,
    pub layers: u128,
    best: [Advice; 2],
}
impl Row {
    fn new(c: &Counts, n: u128, frame: Panel) -> Self {
        let mut best = [Advice::default(); 2];
        let (mut exact, mut literal, mut layers, mut cases) = (0, 0, 0, 1);
        for (index, mix) in [1351u128, 450].into_iter().enumerate() {
            let (mut x, mut y, mut z, mut count) = (0, 0, 0, 0);
            population::distributions(frame.g, n / 1801 * mix, WEEK / 1801 * mix, |r, runs| {
                let a = c.shuffle(r, runs);
                if a.bits > best[index].bits {
                    best[index] = a;
                }
                x = x.max(r.exact_bits);
                y = y.max(a.cut + a.slots * 48 * TICKS);
                z = z.max(a.cut + a.layer);
                count += 1;
            });
            exact += x;
            literal += y;
            layers += z;
            cases *= count;
        }
        let immediate = bytes(best[0].bits + best[1].bits);
        assert_eq!((bytes(exact), cases), (frame.exact, frame.scenarios()));
        let (layers, literal) = (bytes(layers), bytes(literal));
        assert!(frame.exact <= layers && layers <= immediate && immediate <= literal);
        if frame.g.h == 0 {
            assert_eq!(immediate, frame.exact);
        }
        Self {
            frame,
            immediate,
            literal,
            layers,
            best,
        }
    }

    pub fn report(self) -> Value {
        let a = self.frame;
        json!({"h":a.g.h,"b":a.g.b,"d":a.g.d,"cut_only":a.exact,"immediate":self.immediate,
            "layered":self.layers,"fixed_48":self.literal,"witness":self.best.map(Advice::report),
            "same_case_stock":self.best[0].leaves+self.best[1].leaves,"max_burst_stock":a.stock})
    }
}

fn sizes(rows: &[Row], h: u32, d: u128, copies: u128) -> Value {
    let family = rows
        .iter()
        .filter(|r| r.frame.g.h == h && r.frame.g.d == d)
        .collect::<Vec<_>>();
    assert_eq!(family.len(), 61);
    let first = |cost: fn(&Row) -> u128| {
        let Some(i) = family.iter().position(|r| copies * cost(r) <= RAM) else {
            return Value::Null;
        };
        let prev = i.checked_sub(1).map(|idx| {
            let value = copies * cost(family[idx]);
            assert!(value > RAM);
            value
        });
        json!({"b":family[i].frame.g.b,"bytes":copies*cost(family[i]),"previous_bytes":prev,
            "later_excluded":family[i+1..].iter().filter(|r|copies*cost(r)>RAM).count()})
    };
    json!({"h":h,"d":d,"copies":copies,"cuts":first(|r|r.frame.exact),
        "layered":first(|r|r.layers),"immediate":first(|r|r.immediate),
        "literal":first(|r|r.literal)})
}

pub fn grid(n: u128, frames: &[Panel]) -> (Vec<Row>, Value) {
    let c = Counts::new();
    let rows = frames
        .iter()
        .map(|&f| Row::new(&c, n, f))
        .collect::<Vec<_>>();
    let cuts = [1, 4].map(|k| [0, 24, 31, 32, 36, 40, 64].map(|h| sizes(&rows, h, 2, k)));
    let eligible = [1, 4].map(|k| {
        let count = |cost: fn(&Row) -> u128| rows.iter().filter(|r| k * cost(r) <= RAM).count();
        json!({"copies":k,"cuts":count(|r|r.frame.exact),"immediate":count(|r|r.immediate),
            "layered":count(|r|r.layers),"literal":count(|r|r.literal)})
    });
    let examples = rows
        .iter()
        .filter(|r| {
            r.frame.g.h == 32
                && r.frame.g.d == 2
                && matches!(
                    r.frame.g.b,
                    8 | 28 | 29 | 32 | 36 | 37 | 38 | 39 | 40 | 48 | 64
                )
        })
        .map(|r| r.report())
        .collect::<Vec<_>>();
    let mut raw = Vec::with_capacity(rows.len() * 48);
    for r in &rows {
        for value in [r.layers, r.immediate, r.literal] {
            raw.extend_from_slice(&value.to_le_bytes());
        }
    }
    let pin = qoredb_goals::canonical::sha256_hex(&raw);
    (
        rows,
        json!({"advice_sha256":pin,"eligible":eligible,"thresholds":cuts,"examples":examples}),
    )
}
