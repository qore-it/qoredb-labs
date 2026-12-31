//! Dedicated pivot: a full-record replacement and a demotion at each changed cut.
use super::{
    DAY, WEEK,
    cost::{Prices, Work, rate},
    lintel::{RAM, Row},
    planes::scaled,
    rake::Bill,
};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub struct Duty {
    pub row: Row,
    pub position: u128,
    pub calls: u128,
    pub changes: u128,
    pub stock: u128,
    pub scan: u128,
    pub bytes: u128,
    pub logical: u128,
}

impl Duty {
    pub fn new(row: Row, bill: &Bill, position: u128) -> Self {
        let a = row.frame;
        let g = a.g;
        assert_eq!(bill.visits, g.b - 1);
        assert!(bill.paths <= a.cohorts && bill.offers <= WEEK);
        let unit = (u128::from(128 - g.h) + position).div_ceil(64) * 8;
        let stock = (g.b * (u128::from(128 - g.h) + position)).div_ceil(64) * 8 * a.stock;
        // Grant the target's minimum for free on a miss; all fresh
        // names hit an interior gap among b full members.
        let scan = ((g.b - 1) * u128::from(128 - g.h)).div_ceil(64) * 8;
        let changes = WEEK * (g.d + 1) + g.d * bill.groups;
        let logical = (u128::from(128 - g.h) + position) * changes;
        Self {
            row,
            position,
            calls: bill.groups,
            changes,
            stock,
            scan,
            bytes: unit,
            logical,
        }
    }

    pub fn work(self) -> Work {
        Work {
            stock: self.stock,
            reads: WEEK * self.scan,
            traffic: 7 * self.bytes * self.changes,
            width: 96,
            archived: WEEK,
        }
    }

    pub fn base(self, p: &Prices) -> u128 {
        p.bulk(self.work(), 0) + scaled(WEEK * self.scan, 604800)
    }

    pub fn total(self, p: &Prices, transfers: u128) -> u128 {
        self.base(p) + scaled(transfers * self.bytes * self.changes, 604800)
    }

    fn report(self) -> Value {
        let g = self.row.frame.g;
        json!({"h":g.h,"b":g.b,"d":g.d,"ordinal_bits":self.position,
            "stock":self.stock,"min_change_bytes":self.bytes,"direct_scan":self.scan,
            "batch_floor":self.calls,"changes":self.changes,"advice":self.row.report()})
    }
}

#[derive(Default)]
struct Best {
    count: u64,
    fits: u64,
    best: Option<(u128, Duty)>,
}

impl Best {
    fn offer(&mut self, t: Duty, total: u128, cap: u128) {
        self.count += 1;
        self.fits += u64::from(total <= cap);
        if self.best.is_none_or(|(v, _)| total < v) {
            self.best = Some((total, t));
        }
    }
    fn show(&self) -> Value {
        self.best.map_or(Value::Null, |(v, t)| {
            let g = t.row.frame.g;
            json!({"b":g.b,"d":g.d,"h":g.h,"ordinal_bits":t.position,"bps":rate(v),
                "tests":self.count,"fits":self.fits})
        })
    }
}

#[derive(Default)]
struct Cases {
    direct: Best,
    isolated: Best,
    six: Best,
    ideal: Best,
    free: Best,
    once: Best,
    block: Best,
    deferred: Best,
    exposed: Best,
    duplicate: Best,
    wide: Best,
    literal: Best,
    pooled: Best,
    large_blocks: Best,
    packed_fresh: Best,
    duplicate_stock: Best,
    unlimited: Best,
}

impl Cases {
    fn check(&mut self, p: &Prices, t: Duty, round: &Bill) {
        let cap = p.cap;
        let row = t.row;
        let a = row.frame;
        let g = a.g;
        let w = t.work();
        let data = t.total(p, 7);
        let base = t.base(p);
        let seven = |count| base + scaled(7 * t.bytes * count, 604800);
        let residual = WEEK * (g.d + 1);
        let immediate = seven(residual + WEEK * g.d);
        let once = seven(residual + a.cohorts * g.d);
        let grouped =
            p.bulk(w, 0) + scaled(t.scan * WEEK + 7 * 512 * (g.d + 1) * round.groups, 604800);
        // Every complete and incomplete path needs a flush on drain.
        assert!(t.calls >= a.cohorts && once <= data && data <= immediate);
        self.free.offer(t, seven(residual), cap);
        self.block.offer(t, grouped, cap);
        self.direct.offer(t, data, cap);
        self.isolated.offer(t, immediate, cap);
        self.once.offer(t, once, cap);
        self.six.offer(t, t.total(p, 6), cap);
        let logical = base + scaled(7 * t.logical, 8 * 604800);
        self.ideal.offer(t, logical, cap);
        let d = Work {
            archived: WEEK - DAY,
            ..w
        };
        let after = (WEEK - DAY) * (g.d + 1) + round.hot * g.d;
        self.deferred.offer(
            t,
            p.bulk(d, 0) + scaled(t.scan * WEEK + 7 * t.bytes * after, 604800),
            cap,
        );
        let exposed = p.minimum(w).total;
        assert!(exposed >= data);
        self.exposed.offer(t, exposed, cap);
        if t.position == 64 {
            self.wide.offer(t, data, cap);
        }
        if row.literal <= RAM {
            self.literal.offer(t, data, cap);
        }
        let duplicate = p.bulk(w, 0)
            + scaled(
                WEEK * (g.b * u128::from(128 - g.h)).div_ceil(64) * 8
                    + 7 * (residual * t.bytes
                        + round.groups * g.d * u128::from(128 - g.h).div_ceil(64) * 8),
                604800,
            );
        self.duplicate.offer(t, duplicate, cap);
        let old_directory = a.stock * u128::from(128 - g.h).div_ceil(64) * 8;
        let stock = p.bulk(
            Work {
                stock: w.stock + old_directory,
                ..w
            },
            0,
        ) - p.bulk(w, 0);
        self.duplicate_stock.offer(t, duplicate + stock, cap);
        self.large_blocks.offer(
            t,
            p.bulk(w, 0) + scaled(t.scan * WEEK + 7 * 4096 * (g.d + 1) * round.groups, 604800),
            cap,
        );
        let all_changes = t.logical.div_ceil(8);
        // Cross-owner pooling would have to pay for finding and
        // replacing those fragments. This arm waives both costs.
        self.packed_fresh.offer(
            t,
            p.bulk(w, all_changes) + scaled(t.scan * WEEK, 604800),
            cap,
        );
        self.unlimited.offer(
            t,
            p.bulk(w, 0) + scaled(7 * 512 * (g.d + 1) * round.groups, 604800),
            cap,
        );
        let pooled = p.bulk(w, 0) + scaled(WEEK * t.scan + 512 * 7 * round.groups, 604800);
        self.pooled.offer(t, pooled, cap);
    }

    fn show(&self) -> Value {
        json!({"batch_direct":self.direct.show(),"immediate_direct":self.isolated.show(),
            "batch_exposed":self.exposed.show(),"batch_six":self.six.show(),
            "unaligned_change":self.ideal.show(),"free_changed_cuts":self.free.show(),
            "one_per_path":self.once.show(),"one_block_per_leaf":self.block.show(),
            "hot_final_day":self.deferred.show(),"duplicate_minimum":self.duplicate.show(),
            "wide":self.wide.show(),"literal_positions":self.literal.show(),
            "one_block_per_publication":self.pooled.show(),"four_kib_per_leaf":self.large_blocks.show(),
            "duplicate_with_stock":self.duplicate_stock.show(),"paid_bulk_only":self.packed_fresh.show(),
            "one_block_per_leaf_free_scan":self.unlimited.show()})
    }
}

fn threshold(p: &Prices, base: u128, step: u128) -> Value {
    p.cap.checked_sub(base).map_or(Value::Null, |slack| {
        let last = slack / step;
        let at = base + step * last;
        assert!(at <= p.cap && at + step > p.cap);
        json!({"last":last,"last_bps":rate(at),"next_bps":rate(at+step)})
    })
}

pub fn detail(p: &Prices, t: Duty, r: &Bill) -> Value {
    let w = t.work();
    let g = t.row.frame.g;
    let (b, d) = (g.b, g.d);
    let residual = WEEK * (d + 1);
    let charges = |n| t.base(p) + scaled(7 * t.bytes * (residual + n * d), 604800);
    let block = |x| t.base(p) + scaled(7 * x * r.groups * (d + 1), 604800);
    let padded = |x| t.base(p) + scaled(7 * x * t.changes, 604800);
    let cap = p.cap;
    let encoded = p.minimum(w);
    let layouts = [8, 16, 32, 64, 512, 4096].map(|k| {
        let unit = (u128::from(128 - g.h) + t.position).div_ceil(8 * k) * k;
        // Compare separate row changes and one aligned region per
        // affected leaf, waiving any additional blocks beyond the first.
        let cost = padded(unit);
        json!({"unit":k,"per_slot_bps":rate(cost),"per_leaf_bps":rate(block(k))})
    });
    let cold = p.bulk(w, 0) + scaled((b - 1) * WEEK * 16 + 7 * t.bytes * t.changes, 604800);
    json!({"geometry":t.report(),"batch":rate(t.total(p,7)),"batch_exposed":encoded.report(cap),
        "one_per_path":rate(charges(t.row.frame.cohorts)),"immediate":rate(charges(WEEK)),
        "unfactored_scan":rate(cold),"staggered":rate(charges(r.upper+WEEK-r.offers)),
        "change_unit_limit":threshold(p,t.base(p),scaled(7*t.changes,604800)),
        "block_limit":threshold(p,t.base(p),scaled(7*r.groups*(d+1),604800)),
        "publication_limit":threshold(p,charges(0),scaled(7*t.bytes*d,604800)),
        "layouts":layouts})
}

pub fn grid(p: &Prices, rows: &[Row], rounds: &[Bill]) -> (Value, Vec<Duty>) {
    let (mut resident, mut split) = (Cases::default(), Cases::default());
    let mut samples = vec![];
    for &row in rows {
        let g = row.frame.g;
        let r = &rounds[(g.b - 4) as usize];
        for position in [48, 64] {
            let t = Duty::new(row, r, position);
            if row.frame.exact <= RAM {
                split.check(p, t, r);
            }
            if row.immediate <= RAM {
                resident.check(p, t, r);
            }
            if g.h == 32 && matches!(g.b, 8 | 29 | 36 | 40) && g.d == 2 && position == 48 {
                samples.push(detail(p, t, r));
            }
        }
    }
    if p.n == 3_586_439_360_000 {
        assert!(
            resident.direct.fits > 0 && resident.isolated.fits == 0 && resident.exposed.fits == 0
        );
        assert!(split.exposed.fits > 0 && resident.block.fits == 0 && split.block.fits == 0);
        assert!(resident.wide.fits == 0 && resident.literal.fits == 0);
    } else {
        assert!(resident.direct.best.is_none() && split.direct.best.is_none());
    }
    let mut winners = vec![];
    for best in [
        &resident.direct,
        &split.direct,
        &resident.block,
        &split.block,
    ] {
        if let Some((_, t)) = best.best {
            winners.push(t);
        }
    }
    let detailed = winners
        .iter()
        .map(|&t| detail(p, t, &rounds[(t.row.frame.g.b - 4) as usize]))
        .collect::<Vec<_>>();
    (
        json!({"resident":resident.show(),"detached_position":split.show(),"examples":samples,
        "winners":detailed}),
        winners,
    )
}
