use super::{
    DAY, WEEK,
    cost::{Prices, Work, rate},
    planes::scaled,
    spacing::Burst,
};
use serde_json::{Value, json};

#[path = "small.rs"]
mod small;
pub use small::verify as small;

const CAP: u128 = 2_048_000_000_000;

// Put each independently varied adjacent pair in its own domain
// interval. All names not in pairs can keep fixed coordinates.
fn advice(a: Burst, n: u128, minima: bool) -> u128 {
    let scopes = a.seed_counts();
    let mut total = 0;
    for ((full, leaves), mix) in scopes.into_iter().zip([1351, 450]) {
        let sites = if minima { leaves - 1 } else { full - 1 };
        let reserved = (n + WEEK) / 1801 * mix;
        let num = if minima { 1 } else { 2 };
        let width = ((u128::MAX - reserved) / (sites * num)).ilog2();
        assert!(reserved + ((sites * num) << width) < u128::MAX);
        total += sites * u128::from(width);
    }
    total.div_ceil(8)
}

fn base(p: &Prices, stock: u128, archived: u128) -> u128 {
    p.bulk(
        Work {
            stock,
            archived,
            width: 96,
            reads: 0,
            traffic: 0,
        },
        0,
    )
}

fn total(p: &Prices, a: Burst, h: u128, duties: u128) -> u128 {
    let new = WEEK - h;
    base(p, 24 * a.stock * a.b, new)
        + scaled(16 * a.b * WEEK + duties * 24 * (a.d + 1) * new, 604800)
}

#[derive(Default)]
struct Best {
    feasible: u32,
    count: u32,
    best: Option<(u128, Burst, u128)>,
}

impl Best {
    fn test(&mut self, p: &Prices, a: Burst, cost: u128, bytes: u128) {
        self.feasible += u32::from(cost <= p.cap);
        self.count += 1;
        if self.best.is_none_or(|(old, ..)| cost < old) {
            self.best = Some((cost, a, bytes));
        }
    }

    fn report(&self) -> Value {
        self.best.map_or(Value::Null, |(v, a, size)| {
            json!({"bps":rate(v),"b":a.b,"d":a.d,
            "advice_bytes":size,"fits":self.feasible,"cases":self.count})
        })
    }
}

fn at(p: &Prices, b: u128, d: u128) -> Value {
    let a = Burst::new(p.n, b, d);
    let before = total(p, a, 0, 0);
    let step = scaled(7 * (d + 1) * WEEK, 604800);
    let limit = p.cap.checked_sub(before).map(|available| {
        let x = available / step;
        let last = before + x * step;
        assert!(last <= p.cap && last + step > p.cap);
        json!({"max_bytes":x,"last_bps":rate(last),"next_bps":rate(last+step)})
    });
    json!({"b":b,"d":d,"advice_bytes":advice(a,p.n,false),"minimum_rule_bytes":advice(a,p.n,true),
        "old_leaves":a.stock,"no_updates_bps":rate(before),"drain_seven_bps":rate(total(p,a,0,7)),
        "drain_six_bps":rate(total(p,a,0,6)),"last_day_seven_bps":rate(total(p,a,DAY,7)),
        "last_day_six_bps":rate(total(p,a,DAY,6)),"uniform_change":limit})
}

fn screen(p: &Prices, last: u128, radius: u128) -> Value {
    let mut all = Best::default();
    let mut joint = Best::default();
    let mut six = Best::default();
    let mut hot = Best::default();
    let mut lean = Best::default();
    let mut exact = Best::default();
    let mut exact_six = Best::default();
    let mut exact_hot = Best::default();
    let mut exact_lean = Best::default();
    let mut narrow = None;
    let mut widest = None;
    for b in 4..=last {
        for d in 1..=radius {
            let a = Burst::new(p.n, b, d);
            let size = advice(a, p.n, false);
            let minima = advice(a, p.n, true);
            let cost = total(p, a, 0, 7);
            all.test(p, a, cost, size);
            if cost <= p.cap {
                widest = Some(b);
            }
            if minima <= CAP {
                exact.test(p, a, cost, minima);
                exact_six.test(p, a, total(p, a, 0, 6), minima);
                exact_hot.test(p, a, total(p, a, DAY, 7), minima);
                exact_lean.test(p, a, total(p, a, DAY, 6), minima);
            }
            if size > CAP {
                continue;
            }
            narrow.get_or_insert(b);
            joint.test(p, a, cost, size);
            six.test(p, a, total(p, a, 0, 6), size);
            hot.test(p, a, total(p, a, DAY, 7), size);
            lean.test(p, a, total(p, a, DAY, 6), size);
        }
    }
    if p.n == 3_586_439_360_000 {
        assert_eq!(joint.feasible, 0);
        assert!(joint.count > 0 && six.feasible > 0 && hot.feasible > 0);
        assert_eq!(exact.feasible, 0);
        assert!(widest < narrow);
    }
    json!({"max_b":last,"max_d":radius,"all":all.report(),
        "first_width_not_excluded_by_memory":narrow,"widest_affordable_before_memory":widest,
        "seven":joint.report(),"six":six.report(),"seven_hot":hot.report(),
        "six_hot":lean.report(),"exact_low_seven":exact.report(),"exact_low_six":exact_six.report(),
        "exact_low_seven_hot":exact_hot.report(),"exact_low_six_hot":exact_lean.report()})
}

// Beyond the constructed grid use a different trace. With all leaves
// full, open a last leaf, then approach its vacancy from far away on
// every remaining insertion of this cycle. No concurrent slack assumed.
fn tails(p: &Prices) -> Value {
    let wide = base(p, 0, WEEK) + scaled(16 * 129 * WEEK, 604800);
    let mut low = u128::MAX;
    let mut width = 0;
    for b in 4..=128 {
        let mut fills = 0;
        for mix in [1351, 450] {
            let n = p.n / 1801 * mix;
            let t = WEEK / 1801 * mix;
            assert!(n / b >= 11);
            let warm = (b - n % b) % b;
            fills += (t - warm) / b * (b - 1);
        }
        let cost = base(p, p.n * 24, WEEK) + scaled(16 * b * fills + 7 * 24 * 12 * fills, 604800);
        if cost < low {
            low = cost;
            width = b;
        }
    }
    if p.n == 3_586_439_360_000 {
        assert!(low > p.cap && wide > p.cap);
    }
    json!({"wide_direct_scan_bps":rate(wide),"long_carry_bps":rate(low),"long_b":width})
}

pub fn report(p: &Prices) -> Value {
    let samples = [
        (4, 2),
        (8, 2),
        (16, 2),
        (17, 2),
        (18, 2),
        (19, 1),
        (19, 2),
        (20, 2),
        (21, 2),
        (24, 2),
        (26, 3),
        (32, 2),
    ]
    .map(|(b, d)| at(p, b, d));
    json!({"grid":screen(p,32,6),"extended":screen(p,128,10),
        "drain_tails":tails(p),"samples":samples})
}
