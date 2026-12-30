use super::{
    DAY, WEEK,
    ledger::{Params, RECEIPT_CHECKS, SECTOR_BYTES},
    planes::{self, Code, Fixed, TRIANGLES, UNIT},
    trace::{Order, Trace},
};
use serde_json::{Value, json};

const READ: u128 = SECTOR_BYTES * RECEIPT_CHECKS * UNIT;

#[derive(Clone, Copy)]
enum Probes {
    Free,
    Direct,
    TwoDirect,
    Exposed,
    Linked,
    Independent,
}

struct Line {
    point: u8,
    tape: u8,
    without_key: [u128; 5],
    slack: u128,
    tape_byte: [u128; 5],
}

struct Index {
    code: Code,
    stock: [u128; 5],
    write: u128,
    lines: Vec<Line>,
}

pub struct Prices {
    cap: u128,
    clock: u128,
    indices: Vec<Index>,
    separate: Separate,
}

// A still cheaper control for the no-probe exclusion. Allow a
// different code for every old or new byte on either receipt plane.
struct Separate {
    old_code: Code,
    new_code: Code,
    fixed: u128,
    per_byte: u128,
}

impl Separate {
    fn new(p: &Params, f: &Fixed, codes: &[Code]) -> Self {
        let old_code = *codes.iter().min_by_key(|c| c.retained(p, 1)[0]).unwrap();
        let new_code = *codes.iter().min_by_key(|c| c.output(1)).unwrap();
        let per_byte = old_code.retained(p, 1)[0];
        assert_eq!(old_code.retained(p, 1), [per_byte; 5]);
        for &c in codes {
            assert!(c.retained(p, 1).iter().all(|&v| v >= per_byte));
        }
        let point = f
            .without_receipts
            .iter()
            .map(|(_, v)| *v.iter().max().unwrap())
            .min()
            .unwrap();
        let fixed = point + f.nav + 88 * f.n * per_byte + new_code.output(88 * (WEEK - DAY));
        Self {
            old_code,
            new_code,
            fixed,
            per_byte,
        }
    }

    fn floor(&self, w: Work) -> u128 {
        assert!(!w.drain && matches!(w.probe, Probes::Free));
        self.fixed + self.per_byte * w.stock * 512 + self.new_code.output(512 * w.outputs)
    }

    fn three_direct(&self, t: &Trace) -> u128 {
        self.fixed
            + self.per_byte * t.dense * 512
            + self.new_code.output(88 * DAY + WEEK.div_ceil(t.b) * 512)
            + 3 * READ
    }
}

#[derive(Clone, Copy)]
struct Work {
    stock: u128,
    outputs: u128,
    drain: bool,
    probe: Probes,
}

impl Work {
    fn stress(t: &Trace, order: Order, drain: bool, escapes: u128) -> Self {
        Self {
            stock: t.stock(escapes),
            outputs: t.outputs(order, drain, escapes),
            drain,
            probe: Probes::Free,
        }
    }
}

struct Bill {
    base: u128,
    rate: u128,
    layout: (u8, u8, u8),
    fits: usize,
    affordable: Option<(u128, u128, u128)>,
}

impl Bill {
    fn report(&self, w: Work, cap: u128) -> Value {
        let (point, index, tape) = self.layout;
        let limit = self.affordable.map(|(n, a, b)| {
            assert!(a <= cap && b > cap);
            json!({"outputs":n,"last_bps":a.div_ceil(UNIT),"next_bps":b.div_ceil(UNIT)})
        });
        json!({"stock_sectors":w.stock,"outputs":w.outputs,"drained":w.drain,
            "point_index_tape":[point,Code::new(index).name(),Code::new(tape).name()],
            "base_bps":self.base.div_ceil(UNIT),"bps":self.rate.div_ceil(UNIT),
            "margin_bps":(cap/UNIT) as i64-self.rate.div_ceil(UNIT) as i64,
            "extra_direct_reads_per_second":cap.saturating_sub(self.rate)/(UNIT*512),
            "fits":self.fits,"limit":limit})
    }
}

impl Prices {
    pub fn new(p: &Params, f: &Fixed) -> Self {
        let codes = planes::codes(true);
        let mut indices = vec![];
        for &code in &codes {
            let mut lines = vec![];
            for &tape in &codes {
                let held = tape.retained(p, f.n * 88);
                let growth = tape.output(88 * WEEK);
                let tape_byte = tape.retained(p, f.n).map(|v| v + tape.output(WEEK));
                for &(point, other) in &f.without_receipts {
                    lines.push(Line {
                        point,
                        tape: tape.id,
                        slack: tape.output(88 * DAY),
                        tape_byte,
                        without_key: std::array::from_fn(|i| other[i] + held[i] + growth),
                    });
                }
            }
            indices.push(Index {
                code,
                stock: code.retained(p, 512),
                write: code.output(512),
                lines,
            });
        }
        assert_eq!(indices.iter().map(|i| i.lines.len()).sum::<usize>(), 60_016);
        Self {
            indices,
            cap: f.cap,
            clock: f.nav,
            separate: Separate::new(p, f, &codes),
        }
    }

    fn evaluate(&self, w: Work, triangles: bool) -> Bill {
        self.evaluate_with_hint(w, triangles, 0)
    }

    fn evaluate_with_hint(&self, w: Work, triangles: bool, extra: u128) -> Bill {
        assert!(extra == 0 || w.drain);
        let mut best = Bill {
            base: u128::MAX,
            rate: u128::MAX,
            layout: (0, 0, 0),
            fits: 0,
            affordable: None,
        };
        for index in &self.indices {
            if triangles && index.code.id > TRIANGLES {
                continue;
            }
            let key: [u128; 5] = std::array::from_fn(|j| {
                let q = index.code.probes[j];
                let probes = match w.probe {
                    Probes::Free => 0,
                    Probes::Direct => 1,
                    Probes::TwoDirect => 2,
                    Probes::Exposed => q,
                    Probes::Linked => q + 1,
                    Probes::Independent => q * 2,
                };
                index.stock[j] * w.stock + probes * READ
            });
            let written = index.write * w.outputs;
            for line in &index.lines {
                let charge = (0..5)
                    .map(|c| line.without_key[c] + key[c] + extra * line.tape_byte[c])
                    .max()
                    .unwrap()
                    - if w.drain { 0 } else { line.slack };
                let base = charge + written;
                let rate = base + self.clock;
                best.fits += usize::from(rate <= self.cap);
                if rate < best.rate {
                    best.rate = rate;
                    best.base = base;
                    best.layout = (line.point, index.code.id, line.tape);
                }
                if let Some(room) = self.cap.checked_sub(charge + self.clock) {
                    let n = room / index.write;
                    if best.affordable.is_none_or(|(old, ..)| n > old) {
                        let last = charge + self.clock + index.write * n;
                        best.affordable = Some((n, last, last + index.write));
                    }
                }
            }
        }
        if let Some((limit, ..)) = best.affordable {
            assert_eq!(best.fits > 0, w.outputs <= limit);
        }
        best
    }

    fn describe(&self, w: Work) -> Value {
        self.evaluate(w, false).report(w, self.cap)
    }

    fn threshold(&self, t: &Trace, order: Order, separate: bool) -> Value {
        let bill = |n| {
            let w = Work::stress(t, order, false, n);
            if separate {
                self.separate.floor(w)
            } else {
                self.evaluate(w, false).rate
            }
        };
        if bill(0) <= self.cap {
            return json!({"first_escape_count":0});
        }
        if bill(t.owners) > self.cap {
            return Value::Null;
        }
        let (mut lo, mut hi) = (0, t.owners);
        while hi > lo + 1 {
            let mid = (lo + hi) / 2;
            if bill(mid) > self.cap {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (a, b) = (bill(lo), bill(hi));
        assert!(a > self.cap && b <= self.cap);
        json!({"first_escape_count":hi,"previous_bps":a.div_ceil(UNIT),
            "first_bps":b.div_ceil(UNIT),"first_outputs":t.outputs(order,false,hi),
            "first_stock":t.stock(hi)})
    }

    pub fn report(&self, t: &Trace) -> Value {
        use Probes::*;
        let work = |probe| Work {
            stock: t.dense,
            outputs: WEEK.div_ceil(t.b),
            drain: true,
            probe,
        };
        let dense = |probe| self.describe(work(probe));
        let linked = work(Linked);
        let tri = self.evaluate(linked, true);
        let two = self.evaluate(work(TwoDirect), false).rate;
        if two <= self.cap {
            let limit = (self.cap - two) / (512 * UNIT);
            assert!(
                two + limit * 512 * UNIT <= self.cap && two + (limit + 1) * 512 * UNIT > self.cap
            );
        }
        let hints=[0,1,2,3].map(|extra|{
            let cost=|probe|self.evaluate_with_hint(work(probe),false,extra).rate.div_ceil(UNIT);
            json!({"capsule_bytes":88+extra,"one_exposed_bps":cost(Exposed),"linked_bps":cost(Linked)})
        });
        let steady = json!({"direct":dense(Direct),"two_direct":dense(TwoDirect),
            "three_direct_bps":(two+READ).div_ceil(UNIT),
            "three_direct_separate_bps":self.separate.three_direct(t).div_ceil(UNIT),
            "handle_sensitivity":hints,
            "exposed":dense(Exposed),"two_independent":dense(Independent),
            "linked":dense(Linked),"linked_triangles":tri.report(linked,self.cap)});
        let stress = |order| {
            let base = Work::stress(t, order, false, 0);
            let free = self.evaluate(base, false);
            let flexible = self.separate.floor(base);
            assert!(flexible <= free.rate);
            let (old, new) = (self.separate.old_code.name(), self.separate.new_code.name());
            json!({"free":free.report(base,self.cap),"drain":self.describe(Work::stress(t,order,true,0)),
                "free_dense_stock":self.describe(Work{stock:t.dense,..base}),
                "direct":self.describe(Work{probe:Direct,..base}),
                "two_direct":self.describe(Work{probe:TwoDirect,..base}),
                "free_splits":self.threshold(t,order,false),
                "separate":{"bps":flexible.div_ceil(UNIT),"old":old,"new":new,
                    "free_splits":self.threshold(t,order,true)}})
        };
        json!({"load":t.report(),"dense":steady,"fixed":stress(Order::Fixed),
            "feedback":stress(Order::Feedback)})
    }

    pub fn width(&self, t: &Trace) -> Value {
        let minimum = |order| {
            self.evaluate(Work::stress(t, order, false, 0), false)
                .rate
                .div_ceil(UNIT)
        };
        let cheap = |order| {
            self.separate
                .floor(Work::stress(t, order, false, 0))
                .div_ceil(UNIT)
        };
        json!({"capacity":t.b,"fixed_bps":minimum(Order::Fixed),"feedback_bps":minimum(Order::Feedback),
            "separate_fixed_bps":cheap(Order::Fixed),"separate_feedback_bps":cheap(Order::Feedback)})
    }
}
