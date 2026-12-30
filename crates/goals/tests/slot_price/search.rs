use super::{
    DAY, WEEK,
    interval::Bound,
    ledger::{Params, RECEIPT_CHECKS, SECTOR_BYTES},
    planes::{self, Code, Fixed, UNIT},
};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
struct Layout {
    point: u8,
    index: Code,
    outcome: Code,
}

impl Layout {
    fn names(self) -> Value {
        json!([self.point, self.index.name(), self.outcome.name()])
    }
}

#[derive(Default)]
struct Best {
    choice: Option<Layout>,
    peak: u128,
    fits: usize,
    limiting: usize,
}
impl Best {
    fn visit(&mut self, who: Layout, bills: [u128; 5], cap: u128) {
        let (class, &peak) = bills.iter().enumerate().max_by_key(|(_, b)| *b).unwrap();
        self.fits += usize::from(peak <= cap);
        if self.choice.is_none() || peak < self.peak {
            self.choice = Some(who);
            self.peak = peak;
            self.limiting = class;
        }
    }
    fn report(&self, cap: u128) -> Value {
        json!({"layout":self.choice.unwrap().names(),"class":self.limiting,
            "fits":self.fits,"peak_bps":self.peak.div_ceil(UNIT),
            "residual_bps":i64::try_from(cap/UNIT).unwrap()-i64::try_from(self.peak.div_ceil(UNIT)).unwrap()})
    }
}

// Find the largest common integer quantity across the five outage
// classes. Confirm the next integer fails on that same placement.
#[derive(Default)]
struct Ceiling {
    amount: Option<u128>,
    choice: Option<Layout>,
    last: u128,
    next: u128,
}
impl Ceiling {
    fn visit(&mut self, who: Layout, base: [u128; 5], step: [u128; 5], cap: u128) {
        if base.iter().any(|&v| v > cap) {
            return;
        }
        let q = (0..5).map(|c| (cap - base[c]) / step[c]).min().unwrap();
        if self.amount.is_none_or(|old| q > old) {
            let at = |n: u128| (0..5).map(|c| base[c] + n * step[c]).max().unwrap();
            self.last = at(q);
            self.next = at(q + 1);
            assert!(self.last <= cap && self.next > cap);
            self.choice = Some(who);
            self.amount = Some(q);
        }
    }
    fn report(&self) -> Value {
        match self.choice {
            Some(who) => json!({"layout":who.names(),"max":self.amount.unwrap(),
                "last_bps":self.last.div_ceil(UNIT),"next_bps":self.next.div_ceil(UNIT)}),
            None => Value::Null,
        }
    }
}

#[derive(Default)]
struct Panel {
    layouts: usize,
    dense: Best,
    line64: Best,
    line128: Best,
    free: Best,
    fixed: Best,
    fixed_free: Best,
    small_menu: Best,
    ordered: Best,
    joint: Best,
    clock_dense: Best,
    one_pct: Best,
    ten_pct: Best,
    granule: Ceiling,
    clock_granule: Ceiling,
    per_output: Ceiling,
    hits: Ceiling,
    hits64: Ceiling,
    scattered: Scattered,
}

// Single-member read-modify-write sensitivity. A touched code group
// changes two direct copies and one parity. Give away address lookup
// and an empty slot. Charge the old parity, three writes and checks.
#[derive(Default)]
struct Scattered {
    aligned: Best,
    aligned_clock: Best,
    packed_clock: Best,
    waived_clock: Best,
    padded_clock: Best,
    worst_clock: Best,
    with_parent: Best,
    parent_free_writes_clock: Best,
    max_line: Ceiling,
    max_line_clock: Ceiling,
    max_hits_clock: Ceiling,
}

impl Scattered {
    fn measure(
        &mut self,
        who: Layout,
        f: &Fixed,
        paid: [u128; 5],
        size: u128,
        retry: [u128; 5],
        padded: [u128; 5],
    ) {
        let cap = f.cap;
        let line = size.max(32);
        let traffic = 7 * RECEIPT_CHECKS * UNIT;
        let parent = SECTOR_BYTES * RECEIPT_CHECKS * UNIT;
        let b = shifted(paid, line * traffic);
        self.aligned.visit(who, b, cap);
        self.aligned_clock.visit(who, shifted(b, f.nav), cap);
        let slots = SECTOR_BYTES / size;
        let lines = |j: u128| ((j + 1) * size - 1) / 32 - j * size / 32 + 1;
        let total = (0..slots).map(lines).sum::<u128>();
        let worst = (0..slots).map(lines).max().unwrap();
        assert_eq!(traffic % slots, 0);
        self.packed_clock.visit(
            who,
            shifted(paid, f.nav + 32 * total * (traffic / slots)),
            cap,
        );
        let no_old_parity = 6 * RECEIPT_CHECKS * UNIT;
        assert_eq!(no_old_parity % slots, 0);
        self.waived_clock.visit(
            who,
            shifted(paid, f.nav + 32 * total * (no_old_parity / slots)),
            cap,
        );
        self.padded_clock
            .visit(who, shifted(padded, f.nav + line * traffic), cap);
        self.worst_clock
            .visit(who, shifted(paid, f.nav + 32 * worst * traffic), cap);
        self.with_parent.visit(who, shifted(b, parent), cap);
        self.parent_free_writes_clock
            .visit(who, shifted(paid, parent + f.nav), cap);
        self.max_line.visit(who, paid, [traffic; 5], cap);
        self.max_line_clock
            .visit(who, shifted(paid, f.nav), [traffic; 5], cap);
        self.max_hits_clock
            .visit(who, shifted(b, f.nav), retry, cap);
    }

    fn report(&self, cap: u128) -> Value {
        json!({"line_32_or_slot":self.aligned.report(cap),
            "with_clock":self.aligned_clock.report(cap),
            "with_clock_packed_aligned32":self.packed_clock.report(cap),
            "with_clock_packed_free_parity_read":self.waived_clock.report(cap),
            "with_clock_padded_aligned32":self.padded_clock.report(cap),
            "with_clock_worst_aligned32":self.worst_clock.report(cap),
            "with_parent":self.with_parent.report(cap),
            "free_index_writes_clock_parent":self.parent_free_writes_clock.report(cap),
            "max_line":self.max_line.report(),"max_line_clock":self.max_line_clock.report(),
            "max_hits_clock_line32":self.max_hits_clock.report()})
    }
}
fn shifted(b: [u128; 5], v: u128) -> [u128; 5] {
    b.map(|x| x + v)
}
fn sum(a: [u128; 5], b: [u128; 5]) -> [u128; 5] {
    std::array::from_fn(|i| a[i] + b[i])
}

impl Panel {
    fn measure(
        &mut self,
        who: Layout,
        base: [u128; 5],
        f: &Fixed,
        b: &Bound,
        size: u128,
        padding: [[u128; 5]; 2],
    ) {
        self.layouts += 1;
        let cap = f.cap;
        let i = who.index;
        let c = who.outcome;
        // Keep the static installed stock. Grant a full day of slack
        // on *both* split planes for the necessary weekly screen.
        let archive = c.output((WEEK - DAY) * (128 - size));
        let paid = sum(
            base,
            i.probes.map(|v| v * SECTOR_BYTES * RECEIPT_CHECKS * UNIT),
        );
        let floor = shifted(paid, archive);
        let motion = |outputs: u128| i.output((outputs * SECTOR_BYTES).max((WEEK - DAY) * size));
        let cost = motion(b.pages);
        self.free.visit(who, shifted(base, archive + cost), cap);
        self.fixed.visit(who, shifted(floor, motion(b.fixed)), cap);
        self.fixed_free
            .visit(who, shifted(base, archive + motion(b.fixed)), cap);
        self.small_menu
            .visit(who, shifted(floor, motion(b.small_menu)), cap);
        self.ordered.visit(who, shifted(floor, cost), cap);
        self.joint.visit(who, shifted(floor, cost + f.nav), cap);
        // The peak cost of an independent output, holding the same
        // scattered page count. Not a claim about smaller leaf sizes.
        self.per_output
            .visit(who, floor, [i.output(b.pages); 5], cap);

        // Separate optimistic device sensitivity: every new name,
        // **no** backlog growth, one changed atom, no route traffic.
        let steady = shifted(paid, c.output(WEEK * (128 - size)));
        let atom = [i.output(WEEK); 5];
        self.granule.visit(who, steady, atom, cap);
        self.clock_granule
            .visit(who, shifted(steady, f.nav), atom, cap);
        let dense = shifted(steady, i.output(WEEK * size));
        let line = shifted(steady, i.output(WEEK * size.max(64)));
        self.dense.visit(who, dense, cap);
        self.line64.visit(who, line, cap);
        self.line128
            .visit(who, shifted(steady, i.output(WEEK * 128)), cap);
        self.clock_dense.visit(who, shifted(dense, f.nav), cap);
        // Additional hits do not replace new requests. The charge for
        // two capsule sectors at their individual maxima is a safe
        // envelope, not a lower bound on correlated straddles.
        let retry = std::array::from_fn(|j| (i.probes[j] + 2 * c.probes[j]) * SECTOR_BYTES * UNIT);
        self.scattered.measure(
            who,
            f,
            sum(steady, padding[0]),
            size,
            retry,
            sum(steady, padding[1]),
        );
        self.hits.visit(who, dense, retry, cap);
        self.hits64.visit(who, line, retry, cap);
        self.one_pct.visit(
            who,
            sum(dense, retry.map(|v| v * (RECEIPT_CHECKS / 100))),
            cap,
        );
        self.ten_pct.visit(
            who,
            sum(dense, retry.map(|v| v * (RECEIPT_CHECKS / 10))),
            cap,
        );
    }
    fn report(&self, f: &Fixed) -> Value {
        let cap = f.cap;
        json!({"layouts":self.layouts,"fixed_order":self.fixed.report(cap),
            "isolated_update":self.scattered.report(cap),
            "fixed_free_misses":self.fixed_free.report(cap),"order_256_bits":self.small_menu.report(cap),
            "ordered_free_misses":self.free.report(cap),"ordered":self.ordered.report(cap),
            "ordered_and_clock":self.joint.report(cap),"bytes_per_forced_output":self.per_output.report(),
            "steady":{"packed":self.dense.report(cap),"line_max_64":self.line64.report(cap),
                "line_128":self.line128.report(cap),"packed_and_clock":self.clock_dense.report(cap),
                "max_index_bytes":self.granule.report(),"max_index_bytes_with_clock":self.clock_granule.report(),
                "extra_hits_1pct":self.one_pct.report(cap),"extra_hits_10pct":self.ten_pct.report(cap),
                "max_hits_packed":self.hits.report(),"max_hits_line64":self.hits64.report()}})
    }
}

pub fn evaluate(p: &Params, f: &Fixed, b: &Bound, size: u128) -> Value {
    assert_eq!(b.width, SECTOR_BYTES / size);
    let directory = planes::codes(true);
    let outcomes = planes::codes(size != 128);
    let mut all = Panel::default();
    let mut prior = Panel::default();
    let leaves = f.n.div_ceil(b.width);
    let extra = leaves * SECTOR_BYTES - f.n * size;
    for &i in &directory {
        let retained = i.retained(p, f.n * size);
        let rounded = f.n.div_ceil(SECTOR_BYTES / size.max(32)) * SECTOR_BYTES - f.n * size;
        let padding = [i.retained(p, extra), i.retained(p, rounded)];
        for &c in &outcomes {
            let combined = sum(retained, c.retained(p, f.n * (128 - size)));
            for &(point, other) in &f.without_receipts {
                let who = Layout {
                    point,
                    index: i,
                    outcome: c,
                };
                let base = sum(other, combined);
                all.measure(who, base, f, b, size, padding);
                if i.id <= planes::TRIANGLES && c.id <= planes::TRIANGLES {
                    prior.measure(who, base, f, b, size, padding);
                }
            }
        }
    }
    assert_eq!(all.layouts, 31 * directory.len() * outcomes.len());
    if size == 128 {
        assert_eq!(
            prior.dense.peak.div_ceil(UNIT),
            f.report["folio_peak_bps"].as_u64().unwrap() as u128
        );
    }
    json!({"index_bytes":size,"tape_bytes":128-size,"steady_exact_input_bytes":RECEIPT_CHECKS*size,
        "max_fill_index_pages":leaves,"index_padding_bytes":extra,"explicit_24_byte_separators":leaves*24,
        "old_index_bytes":f.n*size,"packing":b.report,"triangles_only":prior.report(f),
        "all":all.report(f)})
}
