use super::{
    WEEK,
    cost::{Prices, Work, rate},
    ledger::Params,
    planes::{Code, Fixed, TRIANGLES, scaled},
    population::{Geometry, Panel},
    transfer::{Format, Service, Shape},
};
use serde_json::{Value, json};

fn limit(p: &Prices, base: u128, step: u128) -> Value {
    p.cap.checked_sub(base).map_or(Value::Null, |room| {
        let n = room / step;
        let last = base + n * step;
        assert!(last <= p.cap && last + step > p.cap);
        json!({"last":n,"last_bps":rate(last),"next_bps":rate(last+step)})
    })
}

fn renewal(p: &Prices, s: Service, w: Work, base: u128) -> Value {
    let g = s.shape.frame.g;
    let unit = s.shape.unit;
    let round = |n: u128| n.div_ceil(unit) * unit;
    let packed = scaled(7 * g.d * WEEK, 604800);
    let charge = scaled(7 * s.cut() * WEEK, 604800);
    let coalesced = scaled(7 * s.cut() * s.shape.frame.cohorts, 604800);
    let directory = round(g.suffix() + 8 + 1 + 1 + 64);
    let old = directory * s.shape.frame.stock + 32 * (96 * p.n).div_ceil(512);
    let written = WEEK * directory * (g.d + 1) + 32 * (96 * WEEK).div_ceil(512);
    let metadata = Work {
        stock: w.stock + old,
        traffic: w.traffic + 7 * written,
        ..w
    };
    let increment = |n| {
        p.minimum(Work {
            reads: w.reads + n * WEEK,
            ..metadata
        })
        .total
    };
    let extra = |rate: u128| limit(p, rate, scaled(WEEK, 604800));
    let affordable = limit(p, base, scaled(7 * s.cut(), 604800));
    // This example gives the first-level table two 64-bit fields
    // per prefix and scope. It cannot index an unbounded namespace.
    let dispatch = 2 * 16 * g.groups();
    let with_dispatch = p
        .minimum(Work {
            stock: metadata.stock + dispatch,
            ..metadata
        })
        .total;
    json!({"max_per_cut_bytes":limit(p,base,packed),"max_rounds_of_d_cuts":affordable,
        "changed_cuts":WEEK*g.d,"distinct_cuts":s.shape.frame.cohorts*g.d,
        "data_extra_direct_bytes":extra(base),"after_cuts_extra_direct_bytes":extra(base+charge),
        "renew_bps":rate(base+charge),"one_per_group_bps":rate(base+coalesced),
        "literal_descriptor_bytes":directory,"descriptor_tape_stock":old,"weekly_descriptor_tape_writes":written,
        "literal_bps":rate(increment(0)),"literal_plus_route_bps":rate(increment(128)),
        "dispatch_bytes":dispatch.to_string(),"literal_with_dispatch_bps":rate(with_dispatch),
        "no_clock_renew_bps":rate(base+charge-p.nav)})
}

pub fn describe(p: &Prices, params: &Params, f: &Fixed, t: Service) -> Value {
    let w = t.work();
    let bill = p.exhaustive(params, f, w, 0, 0);
    let data = bill.total;
    let old = p.minimum(Work {
        reads: w.reads - t.neighbor,
        ..w
    });
    let hits = |n| p.exhaustive(params, f, w, n, t.leaf).report(p.cap);
    let waiver = |n| rate(p.bulk(w, 0) + scaled(n + 7 * t.changes, 604800));
    let isolated = p
        .minimum(Work {
            reads: t.scan * WEEK,
            ..w
        })
        .total;
    let full = p.minimum(Work {
        reads: t.leaf * (t.shape.frame.g.d + 1) * WEEK,
        ..w
    });
    let stock = t.shape.frame.maximum * t.leaf;
    let ceiling = rate(p.minimum(Work { stock, ..w }).total);
    json!({"geometry":t.report(),"service":bill.report(p.cap),"no_old_input_bps":rate(isolated),
        "free_reads_bulk_stock_bps":waiver(0),"direct_bps":waiver(t.scan*WEEK),
        "no_neighbor_read_bps":rate(old.total),"full_reads":full.report(p.cap),
        "additional_one_percent":hits(1801),"additional_ten_percent":hits(18010),
        "maximum_stock_sensitivity_bps":ceiling,"old_membership_bytes":w.stock,
        "renewal":renewal(p,t,w,data)})
}

// A separate concentration control. All members of the larger
// scope are in one prefix. Require one verified COW conversion.
fn migration(p: &Prices, b: u128, d: u128) -> Value {
    let n = 1351 * (p.n / 1801);
    let old_leaves = n.div_ceil(b);
    let narrow = old_leaves * b * 18;
    let wide = old_leaves * b * 20;
    let both = narrow + wide;
    let one = u128::from(u64::MAX);
    let short = (1u128 << 48) - 1;
    let issued = p.n + super::DAY;
    let weeks = (short - issued) / WEEK;
    assert!(issued + weeks * WEEK <= short && issued + (weeks + 1) * WEEK > short);
    let cost = scaled(narrow, 604800) + Code::new(TRIANGLES + 14).output(wide);
    // A distinct, favorable baseline, without any member probes,
    // movement, verification or metadata beyond basic custody.
    let free = Work {
        stock: p.n * 18,
        reads: 0,
        traffic: 0,
        width: 96,
        archived: WEEK,
    };
    let baseline = p.bulk(free, 0);
    let room = p.cap.checked_sub(baseline).unwrap();
    let spans = cost.div_ceil(room);
    assert!((spans - 1) * room < cost && spans * room >= cost);
    let a = Panel::new(p.n, Geometry { b, d, h: 32 });
    let new = Shape {
        frame: a,
        format: Format::Columns,
        ordinal: 8,
        unit: 8,
    }
    .service();
    let full = p.minimum(new.work());
    let both_coded =
        Code::new(TRIANGLES + 14).copies * wide + Code::new(TRIANGLES + 9).copies * narrow;
    let pin_bytes = p.n * 40;
    json!({"large_scope":n,"min_leaves":old_leaves,"narrow_bytes":narrow,"wide_bytes":wide,
        "simultaneous_membership_bytes":both,"complete_short_weeks":weeks,
        "protected_pair_bytes":both_coded.div_ceil(super::planes::UNIT),
        "literal_tape_pin_bytes":pin_bytes,
        "complete_wide_weeks":(one-issued)/WEEK,"conversion_only_bps":rate(cost),
        "otherwise_free_index_bps":rate(baseline),"optimistic_joint_bps":rate(baseline+cost),
        "week_equivalents":spans,"all_wide_burst":full.report(p.cap)})
}

pub fn examples(p: &Prices, params: &Params, f: &Fixed) -> Value {
    let file = Panel::new(p.n, Geometry { h: 32, b: 8, d: 2 });
    let mixed = Shape {
        frame: file,
        format: Format::Mixed,
        ordinal: 6,
        unit: 8,
    }
    .service();
    let wide = Shape {
        frame: file,
        format: Format::Columns,
        ordinal: 8,
        unit: 8,
    }
    .service();
    assert_eq!(
        (mixed.leaf, mixed.scan, mixed.changes),
        (144, 112, 72 * WEEK)
    );
    assert_eq!((wide.leaf, wide.scan, wide.changes), (160, 96, 72 * WEEK));
    let widths = [8, 16, 32, 64, 512].map(|unit| {
        let pair = [Format::Columns, Format::Rows].map(|format| {
            let t = Shape {
                unit,
                format,
                ..mixed.shape
            }
            .service();
            let w = t.work();
            let price = p.minimum(w);
            json!({"layout":format.name(),"leaf":t.leaf,"scan":t.scan,"bps":rate(price.total),
                "changed_bytes":t.changes,"extra_input_bytes":t.movement+t.neighbor})
        });
        json!({"unit":unit,"cases":pair})
    });
    let control = Panel::new(p.n, Geometry { h: 0, b: 8, d: 2 });
    let full = Shape {
        frame: control,
        ..wide.shape
    }
    .service();
    assert_eq!(full.neighbor, 0);
    let replay = p.exhaustive(params, f, full.work(), 0, 0);
    if p.n == 3_586_439_360_000 {
        assert_eq!(rate(replay.total), 7_987_493_214);
    }
    json!({"shuttle":replay.report(p.cap),"mixed":describe(p,params,f,mixed),
        "wide":describe(p,params,f,wide),"other_units":widths,"migration":migration(p,8,2)})
}
