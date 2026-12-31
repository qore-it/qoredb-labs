//! Compute the envelope over fixed layouts, never a different code per loss.
use super::{
    WEEK,
    cost::{Prices, Work, rate},
    ledger::Params,
    loom::{Geometry, MENU, RAM, Tariff},
    planes::{self, Code, Fixed, UNIT, scaled},
    traffic::SECONDS,
};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub struct Workload {
    pub stock: u128,
    pub written: u128,
    pub reads: u128,
    pub plain: u128,
    pub hits: u128,
}

impl Workload {
    pub fn stocked(g: Geometry) -> Self {
        Self {
            stock: g.pages(0) * 512,
            written: 0,
            reads: WEEK,
            plain: 0,
            hits: 0,
        }
    }
    // Specialize to a layout. Both types of hits may straddle two
    // ordered sectors. `reads` already includes any membership hits.
    pub fn class(self, p: &Params, f: &Fixed, c: usize, layout: [u8; 3]) -> u128 {
        let [point, index, tape] = layout;
        let k = Code::new(index);
        let t = Code::new(tape);
        let (mask, base) = f.without_receipts[usize::from(point) - 1];
        assert_eq!(point, mask);
        base[c]
            + f.nav
            + k.retained(p, self.stock)[c]
            + k.output(self.written)
            + t.retained(p, f.n * 96)[c]
            + t.output(WEEK * 96)
            + scaled(self.plain + 512 * self.reads * k.probes[c], SECONDS)
            + 4 * 512 * self.hits * UNIT * t.probes[c]
    }
}

#[derive(Clone, Copy)]
struct Quote {
    cost: u128,
    layout: [u8; 3],
}

impl Quote {
    fn report(self) -> Value {
        let [point, index, tape] = self.layout;
        json!({"bps":rate(self.cost),"layout":[point,Code::new(index).name(),Code::new(tape).name()]})
    }
}

// Once stock and queries are fixed, only the index code affects
// the slope of the publication bill. Retain its best intercept.
pub struct Market {
    choices: Vec<(Code, Quote)>,
}

impl Market {
    pub fn new(p: &Params, f: &Fixed, mut w: Workload) -> Self {
        w.written = 0;
        w.plain = 0;
        let codes = planes::codes(true);
        let mut choices = vec![];
        let mut tests = 0;
        let tapes = codes
            .iter()
            .map(|&t| {
                let base = t.retained(p, 96 * f.n);
                let duty: [u128; 5] = std::array::from_fn(|c| {
                    base[c] + t.output(96 * WEEK) + 4 * 512 * w.hits * UNIT * t.probes[c]
                });
                (t.id, duty)
            })
            .collect::<Vec<_>>();
        for &k in &codes {
            let mut index = k.retained(p, w.stock);
            for (v, q) in index.iter_mut().zip(k.probes) {
                *v += scaled(512 * w.reads * q, SECONDS) + f.nav;
            }
            let mut best = Quote {
                cost: u128::MAX,
                layout: [0; 3],
            };
            for &(point, base) in &f.without_receipts {
                for &(t, held) in &tapes {
                    tests += 1;
                    let cost = (0..5).map(|c| base[c] + index[c] + held[c]).max().unwrap();
                    if cost < best.cost {
                        best = Quote {
                            cost,
                            layout: [point, k.id, t],
                        };
                    }
                }
            }
            assert_eq!(
                best.cost,
                (0..5).map(|c| w.class(p, f, c, best.layout)).max().unwrap()
            );
            choices.push((k, best));
        }
        assert_eq!(tests, 60_016);
        Self { choices }
    }
    fn quote(&self, bytes: u128, plain: u128) -> Quote {
        self.mean(bytes, plain, 1)
    }
    fn mean(&self, bytes: u128, plain: u128, weeks: u128) -> Quote {
        self.choices
            .iter()
            .map(|(k, b)| Quote {
                cost: b.cost + (k.output(bytes) + scaled(plain, SECONDS)).div_ceil(weeks),
                layout: b.layout,
            })
            .min_by_key(|q| q.cost)
            .unwrap()
    }
    fn limit(&self, cap: u128) -> Option<u128> {
        let bytes = self
            .choices
            .iter()
            .filter_map(|(k, q)| cap.checked_sub(q.cost).map(|x| x / k.output(1)))
            .max()?;
        assert!(self.quote(bytes, 0).cost <= cap && self.quote(bytes + 1, 0).cost > cap);
        Some(bytes)
    }
    pub fn report(&self, bytes: u128, plain: u128) -> Value {
        self.quote(bytes, plain).report()
    }
}

// Charge every fresh entry once, even if it lands directly in a fold.
// Each fold must also output the initial population of that arena.
fn output(g: Geometry, folds: u128, weeks: u128) -> u128 {
    let arrivals = WEEK * weeks;
    let all = (arrivals + folds * g.n).div_ceil(g.b);
    let local = g.arenas * (arrivals / g.arenas).div_ceil(g.b) + folds * (g.n / g.b);
    let bases = folds * g.n.div_ceil(g.b);
    let installed = weeks * g.publications().total();
    512 * all.max(local).max(bases).max(installed + bases - folds)
}

// Monotone cost predicate. Include both sides of the integer boundary.
fn limit(max: u128, ok: impl Fn(u128) -> bool) -> Option<u128> {
    if !ok(0) {
        return None;
    }
    let (mut lo, mut hi) = (0, max + 1);
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if ok(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    assert!(ok(lo) && (lo == max || !ok(lo + 1)));
    Some(lo)
}

fn boundary(g: Geometry, t: Tariff, ceiling: u128) -> Value {
    let bill = |r| {
        g.plan(Tariff { bits: 17 + r, ..t }, 7, RAM)
            .map(|p| super::renew::floor(g, &p).bytes)
    };
    let best = limit(8 * g.suffix() - 17, |r| {
        bill(r).is_some_and(|v| v <= ceiling)
    });
    best.map_or(Value::Null, |r| {
        json!({"bits":17+r,"required":bill(r),
        "next":if r+17<8*g.suffix(){bill(r+1)}else{None}})
    })
}

fn read_only(prices: &Prices, g: Geometry, bytes: u128, scans: u128) -> u128 {
    prices.bulk(
        Work {
            stock: g.pages(0) * 512,
            reads: 0,
            traffic: 0,
            width: 96,
            archived: WEEK,
        },
        bytes,
    ) + scaled(512 * scans * WEEK, SECONDS)
}

pub fn price(p: &Params, f: &Fixed, prices: &Prices, g: Geometry) -> Value {
    assert_eq!(g.names(), f.n);
    let w = Workload::stocked(g);
    let book = Market::new(p, f, w);
    let one = book.quote(0, 0);
    let work = Work {
        stock: w.stock,
        reads: 512 * WEEK,
        traffic: 0,
        width: 96,
        archived: WEEK,
    };
    let original = prices.minimum(work);
    assert_eq!(original.total, one.cost);
    let free = Market::new(p, f, Workload { reads: 0, ..w });
    let pair = Market::new(
        p,
        f,
        Workload {
            reads: 2 * WEEK,
            ..w
        },
    );
    let full = 512 * WEEK.div_ceil(g.b);
    let rounded = output(g, 0, 1);
    let untimed = 512 * g.arenas * (7 * g.a).div_ceil(g.b);
    assert!(untimed <= rounded);
    let direct = read_only(prices, g, rounded, 1);
    let intercept = book.limit(f.cap);
    let variants = MENU.map(|t| {
        let mut row = json!({"tariff":t.name});
        for weeks in [1, 2, 4, 8] {
            let Some(plan) = g.plan(t, 7 * weeks, RAM) else {
                continue;
            };
            let count = plan.total();
            let lb=super::renew::floor(g,&plan);
            let bytes=lb.bytes;
            assert!(bytes>=output(g,count,weeks));
            let replay=super::renew::replay(g,&plan,t,&lb);
            // Amortized service at the starting tariff, granting all
            // subsequent additions free storage, audit and repair.
            let required = bytes.div_ceil(weeks);
            let fee = book.mean(bytes, 0, weeks);
            let amortized = fee.cost;
            let fits = amortized <= f.cap;
            let mut cell = json!({"folds":count,"bytes":bytes,"average_week_bytes":required,
                "exposed_bps":rate(amortized),"not_excluded":fits,
                "untimed_bps":rate(book.mean(lb.untimed,0,weeks).cost),
                "older_entries_rewritten":lb.carried,"extra_old_entries":lb.extras,
                "witness":replay,"with_base_input_bps":rate(book.mean(bytes,lb.old_input,weeks).cost)});
            if weeks == 1 {
                let direct = read_only(prices, g, bytes, 1);
                let old_reads = lb.old_input;
                let active = plan.ages[6] * g.a;
                let no_fold = rounded;
                assert!(bytes >= no_fold && direct <= fee.cost);
                assert_eq!(fits, intercept.is_some_and(|lim| bytes <= lim));
                cell["direct_bps"] = json!(rate(direct));
                cell["free_probe"] = free.report(bytes, 0);
                cell["exposed"] = fee.report();
                cell["read_origins"] = book.report(bytes, old_reads);
                cell["uncleared_in_calendar"] = json!(active);
            }
            row[format!("week_{weeks}")] = cell;
        }
        row
    });
    let threshold = intercept.map(|bytes| {
        let folds = limit(7 * g.arenas, |x| output(g, x, 1) <= bytes);
        json!({"bytes":bytes,"bps":rate(book.quote(bytes,0).cost),
            "next_bps":rate(book.quote(bytes+1,0).cost),"max_folds":folds,
            "rule":boundary(g,super::loom::STREAM,bytes),
            "bound_rule":boundary(g,super::loom::BOUND,bytes)})
    });
    let plain = book.quote(rounded, 0);
    assert!(direct <= plain.cost && full <= rounded);
    json!({"h":g.h,"ordinal":g.ordinal,"b":g.b,"stock":w.stock,"before_writes":original.report(prices.cap),
        "full":book.report(full,0),"pooled_bytes":full,"arena_bytes":untimed,
        "untimed":book.report(untimed,0),"timely_bytes":rounded,
        "direct_bps":rate(direct),"one":plain.report(),"two":pair.report(rounded,0),
        "free":free.report(rounded,0),"max":threshold,"rows":variants})
}
