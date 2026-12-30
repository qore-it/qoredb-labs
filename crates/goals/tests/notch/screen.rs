use super::{
    DAY, WEEK,
    cost::{Prices, Work, rate},
    planes::scaled,
    population::Panel,
    transfer::{Format, Service, Shape},
};
use serde_json::{Value, json};

const RAM: u128 = 2_048_000_000_000;

#[derive(Default)]
struct Best {
    trials: usize,
    fits: usize,
    choice: Option<(Service, u128)>,
}
impl Best {
    fn offer(&mut self, t: Service, v: u128, cap: u128) {
        self.trials += 1;
        self.fits += usize::from(v <= cap);
        if self.choice.is_none_or(|(_, x)| x > v) {
            self.choice = Some((t, v));
        }
    }
    fn show(&self) -> Value {
        self.choice.map_or(Value::Null, |(t, v)| {
            let s = t.shape;
            let g = s.frame.g;
            json!({"cases":self.trials,"fits":self.fits,"bps":rate(v),"h":g.h,"b":g.b,"d":g.d,
                "layout":s.format.name(),"ordinal":s.ordinal})
        })
    }
}

#[derive(Default)]
struct Screen {
    any: Best,
    logical: Best,
    aligned: Best,
    paired: Best,
    exact: Best,
    lean_cut: Best,
    cut: Best,
    no_parity: Best,
    long: Best,
    long_cut: Best,
    combined: Best,
    unaligned_group: Best,
    no_neighbor: Best,
    no_input: Best,
    multi: Best,
    hot: Best,
}

// All terms in one week. Charge no update input in these relaxed
// controls, one direct scan per fresh ID, and grant perfect protection
// packing for old stock and checked tape growth separately.
fn optimistic(p: &Prices, t: Service, h: u128) -> u128 {
    let w = t.work();
    let a = t.shape.frame;
    let stock = a.stock * a.g.b * t.shape.slot();
    p.bulk(
        Work {
            stock,
            archived: WEEK - h,
            ..w
        },
        0,
    ) + scaled(
        a.g.b * a.g.suffix() * WEEK + 7 * t.shape.slot() * (a.g.d + 1) * (WEEK - h),
        604800,
    )
}

impl Screen {
    fn visit(&mut self, p: &Prices, t: Service) {
        let w = t.work();
        let a = t.shape.frame;
        let cheap = p.bulk(w, 0) + scaled(t.scan * WEEK + w.traffic, 604800);
        let data = p.minimum(w).total;
        assert!(cheap <= data);
        self.any.offer(t, data, p.cap);
        if a.paired <= RAM {
            self.paired.offer(t, data, p.cap);
        }
        if a.exact > RAM {
            return;
        }
        let logical = optimistic(p, t, 0);
        let cut = scaled(7 * t.cut() * WEEK, 604800);
        let extra = scaled(7 * a.g.suffix() * a.g.d * WEEK, 604800);
        assert!(logical <= cheap && extra <= cut);
        self.logical.offer(t, logical, p.cap);
        self.aligned.offer(t, cheap, p.cap);
        self.exact.offer(t, data, p.cap);
        if 4 * a.exact <= RAM {
            self.multi.offer(t, data, p.cap);
        }
        self.no_input.offer(
            t,
            p.minimum(Work {
                reads: t.scan * WEEK,
                ..w
            })
            .total,
            p.cap,
        );
        self.no_neighbor.offer(
            t,
            p.minimum(Work {
                reads: t.scan * WEEK + t.movement,
                ..w
            })
            .total,
            p.cap,
        );
        self.lean_cut.offer(t, cheap + extra, p.cap);
        self.cut.offer(t, data + cut, p.cap);
        self.no_parity.offer(
            t,
            data + cut - scaled(t.changes + t.cut() * WEEK, 604800),
            p.cap,
        );
        if t.shape.ordinal == 8 {
            self.long.offer(t, data, p.cap);
            self.long_cut.offer(t, data + cut, p.cap);
        }
        // Only bill each final changing separator once per working
        // path, even when membership itself changes serially.
        self.combined
            .offer(t, data + scaled(7 * t.cut() * a.cohorts, 604800), p.cap);
        self.unaligned_group.offer(
            t,
            data + scaled(7 * a.g.suffix() * a.g.d * a.cohorts, 604800),
            p.cap,
        );
        self.hot.offer(t, optimistic(p, t, DAY), p.cap);
    }

    fn report(&self) -> Value {
        json!({"no_ram_gate":self.any.show(),"paired_ram":self.paired.show(),
            "exact_ram":self.exact.show(),"logical_direct":self.logical.show(),
            "aligned_direct":self.aligned.show(),"direct_plus_unaligned_cuts":self.lean_cut.show(),
            "separate_cuts":self.cut.show(),"no_parity_with_cuts":self.no_parity.show(),
            "wide":self.long.show(),"wide_with_cuts":self.long_cut.show(),
            "one_cut_per_group":self.combined.show(),"unaligned_group_cuts":self.unaligned_group.show(),
            "no_neighbor_read":self.no_neighbor.show(),"no_extra_inputs":self.no_input.show(),
            "four_copies":self.multi.show(),"logical_final_day":self.hot.show()})
    }
}

pub fn grid(p: &Prices, rows: &[Panel]) -> (Value, Vec<Service>) {
    let mut all = Screen::default();
    let mut by_prefix = vec![];
    let mut local = Screen::default();
    let mut high = vec![];
    let mut fixed = Screen::default();
    let mut winners = vec![];
    for &a in rows {
        for ordinal in [6, 8] {
            for format in [
                Format::Columns,
                Format::Rows,
                Format::Mixed,
                Format::SpareZero,
            ] {
                if matches!(format, Format::Mixed | Format::SpareZero)
                    && (a.g.suffix() != 12 || ordinal != 6)
                {
                    continue;
                }
                let t = Shape {
                    frame: a,
                    format,
                    unit: 8,
                    ordinal,
                }
                .service();
                all.visit(p, t);
                if a.g.h % 8 == 0 || (28..=38).contains(&a.g.h) {
                    local.visit(p, t);
                }
                if a.g.h == 32 {
                    fixed.visit(p, t);
                }
            }
        }
        if a.g.d == 6 && a.g.b == 64 {
            if local.any.trials > 0 {
                by_prefix.push(json!({"h":a.g.h,"free_route":local.any.show(),
                    "exact":local.exact.show(),"cut":local.cut.show(),"logical":local.logical.show()}));
            }
            local = Screen::default();
        }
    }
    if p.n == 3_586_439_360_000 {
        assert_eq!(
            (all.exact.fits, all.long.fits, all.combined.fits),
            (0, 0, 0)
        );
        assert!(all.no_input.fits > 0 && all.no_neighbor.fits == 0);
        assert!(all.any.fits > 0 && all.exact.trials > 0 && all.aligned.fits > 0);
        assert!(all.paired.fits > 0 && all.lean_cut.fits == 0 && all.cut.fits == 0);
    } else {
        assert_eq!(all.exact.trials, 0);
    }
    for (kind, row) in [
        ("data", &all.exact),
        ("renewal", &all.cut),
        ("wide", &all.long),
        ("fixed", &fixed.exact),
        ("direct", &all.aligned),
        ("flexible", &all.paired),
    ] {
        if let Some((t, _)) = row.choice {
            high.push(kind);
            winners.push(t);
        }
    }
    (
        json!({"overall":all.report(),"high32":fixed.report(),"prefixes":by_prefix,"winners":high}),
        winners,
    )
}
