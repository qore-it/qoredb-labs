use super::{
    WEEK, advice,
    cost::{Price, Prices, Work, rate},
    ledger::Params,
    planes::{Fixed, scaled},
    spacing::Burst,
    touches::{Layout, Tile},
};
use serde_json::{Value, json};

const RAM: u128 = 2_048_000_000_000;
const GRANULES: [u128; 5] = [8, 16, 32, 64, 512];

#[derive(Clone, Copy, Default)]
struct Minimum {
    feasible: usize,
    evaluated: usize,
    best: Option<(u128, Tile)>,
}

impl Minimum {
    fn test(&mut self, t: Tile, price: u128, cap: u128) {
        self.evaluated += 1;
        self.feasible += usize::from(price <= cap);
        if self.best.is_none_or(|(a, _)| price < a) {
            self.best = Some((price, t));
        }
    }

    fn report(self) -> Value {
        self.best.map_or(Value::Null, |(x, t)| {
            json!({"bps":rate(x),"b":t.burst.b,"d":t.burst.d,
            "layout":t.layout.name(),"fits":self.feasible,"cases":self.evaluated})
        })
    }
}

// A concrete metadata control, not a universal negative-proof cost.
// Two separate leaf seals, scope, cut, count and eight-byte address.
fn explicit(n: u128, t: Tile, w: Work) -> Work {
    let (directory, traffic) = t.descriptors();
    let old = 32 * (n * w.width).div_ceil(512);
    let new = 32 * (WEEK * w.width).div_ceil(512);
    Work {
        stock: w.stock + directory + old,
        traffic: w.traffic + traffic + 7 * new,
        ..w
    }
}

fn no_old_parity(w: Work) -> Work {
    assert_eq!(w.traffic % 7, 0);
    Work {
        traffic: w.traffic / 7 * 6,
        ..w
    }
}

fn cutover(prices: &Prices, t: Tile, w: Work) -> Value {
    let base = prices.minimum(Work { traffic: 0, ..w }).total;
    let step = scaled(7 * (t.burst.d + 1) * WEEK, 604800);
    if base > prices.cap {
        return Value::Null;
    }
    let n = (prices.cap - base) / step;
    let last = base + step * n;
    assert!(last <= prices.cap && last + step > prices.cap);
    json!({"max_uniform_change_bytes":n,"last_bps":rate(last),"next_bps":rate(last+step)})
}

fn sweep(prices: &Prices, g: u128, one_page: &[u128]) -> Value {
    let mut records = [Minimum::default(); 12];
    let mut one = [Minimum::default(); 2];
    for b in 4..=32 {
        for d in 1..=6 {
            let a = Burst::new(prices.n, b, d);
            for layout in [Layout::Row, Layout::Columns] {
                let t = Tile::exact(a, g, layout);
                let paid = t.work(false, true);
                let aggregate = t.work(true, true);
                let (pending, changed) = t.sparse_bulk();
                let best = |w| prices.minimum(w).total;
                let price = best(paid);
                let no_input = best(Work {
                    reads: WEEK * t.probe(),
                    ..paid
                });
                let free = best(Work { reads: 0, ..paid });
                let metadata = explicit(prices.n, t, paid);
                let probe_extra = best(Work {
                    reads: paid.reads + 128 * WEEK,
                    ..paid
                });
                let strict = best(Work {
                    stock: a.strict_stock * t.leaf(),
                    ..paid
                });
                let dense = best(Work {
                    stock: prices.n.div_ceil(b) * t.leaf(),
                    ..paid
                });
                assert!(dense <= price && strict <= price && free <= no_input && no_input <= price);
                let amounts = [
                    price,
                    free,
                    no_input,
                    best(no_old_parity(paid)),
                    best(aggregate),
                    prices.bulk(pending, changed),
                    prices.bulk(paid, paid.traffic / 7),
                    strict,
                    dense,
                    best(metadata),
                    probe_extra,
                    price - prices.nav,
                ];
                for (record, amount) in records.iter_mut().zip(amounts) {
                    record.test(t, amount, prices.cap);
                }
                for (count, record) in [1, 4].into_iter().zip(&mut one) {
                    if count * one_page[(b - 4) as usize] <= RAM {
                        record.test(t, price, prices.cap);
                    }
                }
            }
        }
    }
    let [
        isolated,
        free,
        miss,
        parity,
        combined,
        hot,
        bulk,
        strict,
        dense,
        metadata,
        route,
        clock,
    ] = records.map(Minimum::report);
    let [single, four] = one.map(Minimum::report);
    json!({"granule":g,"isolated":isolated,"free_reads":free,"miss_only":miss,"free_parity_read":parity,
    "combined":combined,"cheap_bulk_hot_free_reads":hot,"cheap_bulk_drain_free_reads":bulk,
    "unique_nearest":strict,"perfect_stock":dense,"explicit_metadata":metadata,"plus_128_read":route,
    "no_clock":clock,"not_excluded_one_copy":single,"not_excluded_four_copies":four})
}

fn extra(prices: &Prices, w: Work, base: Price) -> Value {
    if base.total > prices.cap {
        return Value::Null;
    }
    let limit = (prices.cap - base.total) / scaled(WEEK, 604800);
    let last = base.total + scaled(WEEK * limit, 604800);
    let next = last + scaled(WEEK, 604800);
    assert!(last <= prices.cap && next > prices.cap);
    // A degraded extra access can change the winning layout.
    let price = |more| {
        prices
            .minimum(Work {
                reads: w.reads + more * WEEK,
                ..w
            })
            .total
    };
    let (mut lo, mut hi) = (0, limit + 1);
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if price(mid) > prices.cap {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let (a, b) = (price(lo), price(hi));
    assert!(a <= prices.cap && b > prices.cap);
    json!({"max_direct_bytes":limit,"last_direct_bps":rate(last),"next_direct_bps":rate(next),
        "max_exposed_bytes":lo,"last_exposed_bps":rate(a),"next_exposed_bps":rate(b)})
}

fn arm(prices: &Prices, p: &Params, f: &Fixed, t: Tile) -> Value {
    let w = t.work(false, true);
    let b = t.burst;
    let old = t.work(false, false);
    let m = explicit(f.n, t, w);
    let price = prices.exhaustive(p, f, w, 0, 0);
    let cost = |w| rate(prices.minimum(w).total);
    let enforced = Work {
        reads: WEEK * (b.d + 1) * t.leaf(),
        ..w
    };
    let h = |q| prices.exhaustive(p, f, w, q, t.leaf()).report(f.cap);
    let mm = prices.exhaustive(p, f, m, 1801, t.leaf());
    let charges =
        [(16, 24, 96), (12, 18, 96), (8, 14, 96), (8, 14, 88)].map(|(name, width, tape)| {
            let reduced = Tile {
                name,
                width,
                tape,
                ..t
            };
            json!({"name":name,"slot":width,"answer":tape,"bps":cost(reduced.work(false,true))})
        });
    // Dense one-slot updates, no carried old member. At 8 B
    // granularity neither field straddles an extra transfer unit.
    let one = Work {
        stock: f.n.div_ceil(b.b) * t.leaf(),
        reads: t.probe() * WEEK,
        traffic: 7 * t.first_cell() * WEEK,
        ..w
    };
    let (_, input) = t.total(false);
    let journal = Work {
        traffic: w.traffic + 2 * (w.traffic / 7),
        ..w
    };
    let (hot, changes) = t.sparse_bulk();
    let raw = t.leaf() * b.stock + f.n * w.width;
    json!({"geometry":t.report(),"isolated":price.report(f.cap),"miss_only_bps":cost(old),
        "no_read_bps":cost(Work{reads:0,..w}),"combined_bps":cost(t.work(true,true)),
        "no_clock_bps":rate(price.total-prices.nav),"raw_retained_bytes":raw,
        "one_extra_parity_bps":cost(Work{traffic:w.traffic+w.traffic/7,..w}),
        "read_all_touched_bps":cost(enforced),"uncoded_undo_write_check_bps":cost(journal),
        "minimal_old_input_bytes":input,"ordinary_stock_extra_bytes":m.stock-w.stock,
        "metadata_bps":cost(m),"metadata_hits_one_percent":mm.report(f.cap),
        "both_one_percent":h(1801),"both_ten_percent":h(18010),
        "first_slot_dense_bps":cost(one),"bulk_hot_waive_reads_bps":rate(prices.bulk(hot,changes)),
        "additional":extra(prices,w,price),"ceiling":cutover(prices,t,w),"factoring":charges})
}

pub fn panel(prices: &Prices, p: &Params, f: &Fixed) -> Value {
    let one_page = (4..=32)
        .map(|b| advice::bytes(f.n, b, 1))
        .collect::<Vec<_>>();
    let sweep = GRANULES.map(|g| sweep(prices, g, &one_page));
    for row in &sweep {
        if f.n == 3_586_439_360_000 {
            assert_eq!(row["not_excluded_one_copy"]["fits"], 0);
            assert_eq!(row["explicit_metadata"]["fits"], 0);
        } else {
            assert!(row["not_excluded_one_copy"].is_null());
        }
        assert!(row["not_excluded_four_copies"].is_null());
    }
    let file = Burst::new(f.n, 8, 2);
    let examples = [(8, 2, 8), (8, 2, 16), (8, 2, 32), (16, 2, 8), (24, 2, 8)].map(|(b, d, g)| {
        arm(
            prices,
            p,
            f,
            Tile::exact(Burst::new(f.n, b, d), g, Layout::Columns),
        )
    });
    let row = arm(prices, p, f, Tile::exact(file, 8, Layout::Row));
    json!({"sweep":sweep,"examples":examples,"file_row":row,"one_page":one_page})
}
