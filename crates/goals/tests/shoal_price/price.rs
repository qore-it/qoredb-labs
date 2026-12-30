use super::{
    DAY, SLOTS, WEEK, area,
    ledger::{Params, RECEIPT_CHECKS, SECTOR_BYTES},
    memory,
    planes::{self, Fixed, UNIT},
};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub enum Tariff {
    Direct,
    Exposed,
    Second,
    Free,
}

// For each index code the variable cost per output is the same
// under all losses. Minimize the worst fixed bill first. This is an
// exact lower envelope, not a different placement for each outage.
pub struct Line {
    masks: (u8, u8, u8),
    intercept: u128,
    step: u128,
}

pub struct Envelope {
    lines: Vec<Line>,
    cap: u128,
}
impl Envelope {
    pub fn new(p: &Params, f: &Fixed, tariff: Tariff, clock: bool, drain: bool) -> Self {
        let keys = SECTOR_BYTES * f.n.div_ceil(SLOTS);
        let tape = f.n * 104;
        let input = if drain { WEEK } else { WEEK - DAY };
        let codes = planes::codes(true);
        let mut lines = vec![];
        for &index in &codes {
            let mut best = (u128::MAX, 0, 0);
            let mut constant = index.retained(p, keys);
            for (c, b) in constant.iter_mut().enumerate() {
                let reads = match tariff {
                    Tariff::Direct => 1,
                    Tariff::Exposed => index.probes[c],
                    Tariff::Free => 0,
                    Tariff::Second => 2,
                };
                *b += reads * RECEIPT_CHECKS * SECTOR_BYTES * UNIT;
                if clock {
                    *b += f.nav;
                }
            }
            for &outcome in &codes {
                let fixed = outcome.retained(p, tape);
                let append = outcome.output(104 * input);
                for &(pm, other) in &f.without_receipts {
                    let worst = (0..5)
                        .map(|c| constant[c] + fixed[c] + other[c])
                        .max()
                        .unwrap();
                    best = best.min((worst + append, pm, outcome.id));
                }
            }
            lines.push(Line {
                masks: (best.1, index.id, best.2),
                intercept: best.0,
                step: index.output(SECTOR_BYTES),
            });
        }
        Self { lines, cap: f.cap }
    }
    fn best(&self, pages: u128) -> (u128, (u8, u8, u8)) {
        self.lines
            .iter()
            .map(|l| (l.intercept + pages * l.step, l.masks))
            .min()
            .unwrap()
    }
    pub fn rate(&self, pages: u128) -> Value {
        let (bill, (p, i, c)) = self.best(pages);
        json!({"pages":pages,"peak_bps":bill.div_ceil(UNIT),"not_excluded":bill<=self.cap,
            "layout":[p,planes::Code::new(i).name(),planes::Code::new(c).name()]})
    }
    pub fn ceiling(&self) -> Option<u128> {
        let pages = self
            .lines
            .iter()
            .filter_map(|l| self.cap.checked_sub(l.intercept).map(|v| v / l.step))
            .max()?;
        assert!(self.best(pages).0 <= self.cap && self.best(pages + 1).0 > self.cap);
        Some(pages)
    }
    fn max_homes(&self, drain: bool) -> Option<u128> {
        let cap = self.ceiling()?;
        let fits = |m| area::possible(WEEK, DAY, m, SLOTS, drain, cap);
        if !fits(1) {
            return None;
        }
        if fits(WEEK) {
            return Some(WEEK);
        }
        let (mut lo, mut hi) = (1, WEEK);
        while lo + 1 < hi {
            let m = (lo + hi) / 2;
            if fits(m) {
                lo = m;
            } else {
                hi = m;
            }
        }
        assert!(fits(lo) && !fits(lo + 1));
        Some(lo)
    }
    pub fn limit(&self, drain: bool) -> Value {
        let Some(ceiling) = self.ceiling() else {
            return json!({"zero":self.rate(0),"max_pages":null});
        };
        json!({"max_pages":ceiling,"last":self.rate(ceiling),"next":self.rate(ceiling+1),
            "max_homes_capped_at_week":self.max_homes(drain)})
    }
    fn min_buffer(&self, m: u128) -> Option<u128> {
        let cap = self.ceiling()?;
        let fits = |h| area::possible(WEEK, h, m, SLOTS, false, cap);
        let (mut lo, mut hi) = (0, WEEK);
        while lo < hi {
            let h = (lo + hi) / 2;
            if fits(h) {
                hi = h;
            } else {
                lo = h + 1;
            }
        }
        assert!(fits(lo) && (lo == 0 || !fits(lo - 1)));
        Some(lo)
    }
}

pub fn report(p: &Params, pb: u128) -> Value {
    use Tariff::*;
    let f = planes::fixed(p, pb);
    let direct = Envelope::new(p, &f, Direct, true, false);
    let exposed = Envelope::new(p, &f, Exposed, true, false);
    let no_clock = Envelope::new(p, &f, Exposed, false, false);
    let drain = Envelope::new(p, &f, Direct, true, true);
    let free = Envelope::new(p, &f, Free, true, false);
    let second = Envelope::new(p, &f, Second, true, false);
    let mut rows = vec![];
    for route in memory::variants() {
        let m = route.min_homes(f.n);
        let pages = area::outputs(WEEK, DAY, m, SLOTS, false);
        let complete = area::outputs(WEEK, DAY, m, SLOTS, true);
        let minimum = direct
            .max_homes(false)
            .filter(|&max| max < WEEK)
            .map(|max| route.bytes(f.n, max));
        rows.push(json!({"copies":route.copies,"packed_map":route.cells,"charge_front":route.front,
            "min_homes":m,"label_and_front_floor":route.bytes(f.n,m),
            "one_fewer_home":route.bytes(f.n,m-1),"min_bytes_at_direct_limit":minimum,
            "minimum_pending_direct":direct.min_buffer(m),"min_pages":pages,"drain_pages":complete,
            "direct":direct.rate(pages),"exposed":exposed.rate(pages),"without_clock":no_clock.rate(pages),
            "drain":drain.rate(complete),"free":free.rate(pages)}));
    }
    json!({"control":f.report,"map":memory::actual(f.n),"rows":rows,
        "feedback":super::adaptive::report(f.n,&direct,&exposed,&free),
        "limits":{"direct":direct.limit(false),"exposed":exposed.limit(false),
            "drain":drain.limit(true),"without_clock":no_clock.limit(false),
            "free":free.limit(false),"two_direct":second.limit(false)}})
}
