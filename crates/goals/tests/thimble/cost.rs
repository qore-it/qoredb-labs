//! Keep the placement fixed across losses. Amounts are bytes, not commands.
use super::{
    WEEK,
    ledger::{Params, RECEIPT_CHECKS},
    planes::{self, Code, Fixed, UNIT, scaled},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub fn rate(x: u128) -> u128 {
    x.div_ceil(UNIT)
}

#[derive(Clone, Copy)]
pub struct Work {
    pub stock: u128,
    pub reads: u128,
    pub traffic: u128,
    pub width: u128,
    pub archived: u128,
}

#[derive(Clone, Copy)]
pub struct Price {
    pub total: u128,
    pub layout: [u8; 3],
}

impl Price {
    pub fn report(self, cap: u128) -> Value {
        let [point, k, t] = self.layout;
        json!({"bps":rate(self.total),"layout":[point,Code::new(k).name(),Code::new(t).name()],
            "margin_bps":rate(cap) as i64-rate(self.total) as i64})
    }
}

#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
struct Class {
    base: u128,
    per_byte: u128,
    probes: u128,
}

struct Line {
    point: u8,
    index: u8,
    classes: [Class; 5],
}

pub struct Prices {
    pub n: u128,
    pub cap: u128,
    pub nav: u128,
    lines: Vec<Line>,
    tape: Vec<(u8, u128, u128)>,
    base: u128,
    held: u128,
    per_write: u128,
}

impl Prices {
    pub fn new(p: &Params, f: &Fixed) -> Self {
        let codes = planes::codes(true);
        let mut lines = vec![];
        let mut seen = BTreeSet::new();
        let mut tape = vec![];
        let mut per_write = u128::MAX;
        let mut held = u128::MAX;
        for &k in &codes {
            let old = k.retained(p, 1);
            let minimum = *old.iter().min().unwrap();
            held = held.min(minimum);
            per_write = per_write.min(k.output(1));
            // An optimistic per-tape price. Check below that the
            // minimum is attained uniformly, not just for one loss.
            tape.push((k.id, minimum, k.output(1)));
            for &(point, other) in &f.without_receipts {
                let mut classes = std::array::from_fn(|i| Class {
                    base: other[i] + f.nav,
                    per_byte: old[i],
                    probes: k.probes[i],
                });
                classes.sort_unstable();
                if seen.insert(classes) {
                    lines.push(Line {
                        point,
                        index: k.id,
                        classes,
                    });
                }
            }
        }
        let base = f
            .without_receipts
            .iter()
            .map(|(_, row)| *row.iter().max().unwrap())
            .min()
            .unwrap()
            + f.nav;
        let me = Self {
            n: f.n,
            cap: f.cap,
            nav: f.nav,
            lines,
            tape,
            base,
            held,
            per_write,
        };
        for archived in [WEEK, WEEK - super::DAY] {
            let (id, price) = me.tape_byte(archived);
            let code = Code::new(id);
            assert_eq!(
                code.retained(p, f.n).map(|v| v + code.output(archived)),
                [price; 5]
            );
        }
        me
    }

    fn tape_byte(&self, archived: u128) -> (u8, u128) {
        self.tape
            .iter()
            .map(|&(id, a, b)| (id, self.n * a + archived * b))
            .min_by_key(|v| v.1)
            .unwrap()
    }

    pub fn minimum(&self, w: Work) -> Price {
        let (tape, per) = self.tape_byte(w.archived);
        let fixed = scaled(w.traffic, 604800) + per * w.width;
        let reads = scaled(w.reads, 604800);
        self.lines
            .iter()
            .map(|line| {
                let worst = line
                    .classes
                    .iter()
                    .map(|c| c.base + w.stock * c.per_byte + reads * c.probes)
                    .max()
                    .unwrap();
                Price {
                    total: worst + fixed,
                    layout: [line.point, line.index, tape],
                }
            })
            .min_by_key(|x| x.total)
            .unwrap()
    }

    // The cheaper relaxation waives lookups and uses bulk protection
    // on all changed bytes without a parity read or a switching fee.
    pub fn bulk(&self, w: Work, changed: u128) -> u128 {
        self.base
            + self.held * (w.stock + self.n * w.width)
            + self.per_write * (changed + w.archived * w.width)
    }

    pub fn exhaustive(
        &self,
        p: &Params,
        f: &Fixed,
        w: Work,
        per_second: u128,
        extra_index: u128,
    ) -> Price {
        let mut best = Price {
            total: u128::MAX,
            layout: [0; 3],
        };
        let mut count = 0;
        let codes = planes::codes(true);
        for &k in &codes {
            let read = scaled(w.reads, 604800) + per_second * extra_index * UNIT;
            let stock = k.retained(p, w.stock);
            for &t in &codes {
                let held = t.retained(p, w.width * f.n);
                let writes = scaled(w.traffic, 604800) + t.output(w.width * w.archived) + f.nav;
                // One retry plus an independent reverse per unit of demand.
                let more: [u128; 5] = std::array::from_fn(|i| {
                    stock[i]
                        + held[i]
                        + writes
                        + read * k.probes[i]
                        + 4 * 512 * per_second * UNIT * t.probes[i]
                });
                for &(point, row) in &f.without_receipts {
                    let total = (0..5).map(|i| row[i] + more[i]).max().unwrap();
                    count += 1;
                    if total < best.total {
                        best = Price {
                            total,
                            layout: [point, k.id, t.id],
                        };
                    }
                }
            }
        }
        assert_eq!(count, 60_016);
        if per_second == 0 {
            assert_eq!(best.total, self.minimum(w).total);
        }
        best
    }

    pub fn controls(&self, p: &Params, f: &Fixed) -> Value {
        let baseline = Work {
            stock: f.n.div_ceil(21) * 512,
            reads: 512 * WEEK,
            traffic: 7 * 32 * WEEK,
            width: 104,
            archived: WEEK,
        };
        // The exact scaled 31/21 transfer bill need not be an integer
        // number of bytes over a week.
        let one = self.exhaustive(p, f, baseline, 0, 0).total;
        let each = 32 * RECEIPT_CHECKS * UNIT;
        assert_eq!(each % 21, 0);
        let packed = one + 7 * 10 * (each / 21);
        let waived = packed - 31 * (each / 21);
        let two = Work {
            stock: f.n.div_ceil(36) * 512,
            reads: 0,
            traffic: 0,
            width: 96,
            archived: WEEK,
        };
        let mut dense = u128::MAX;
        for line in &self.lines {
            let cost = line
                .classes
                .iter()
                .map(|c| c.base + two.stock * c.per_byte)
                .max()
                .unwrap()
                + Code::new(line.index).output(512 * WEEK.div_ceil(36))
                + 96 * self.tape_byte(WEEK).1
                + 2 * 512 * RECEIPT_CHECKS * UNIT;
            dense = dense.min(cost);
        }
        if f.n == 3_586_439_360_000 {
            assert_eq!(
                [one, packed, waived, dense].map(rate),
                [7_997_292_915, 8_016_503_582, 8_007_996_001, 7_934_011_295]
            );
        }
        json!({"uniform_32_bps":rate(one),"line_share_bps":rate(packed),
            "waive_old_parity_bps":rate(waived),"ballast_36_96_direct_pair_bps":rate(dense),
            "layout_classes":self.lines.len(),"full_layouts":60_016})
    }
}
