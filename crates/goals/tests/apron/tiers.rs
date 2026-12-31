//! One shared budget split by storage role. No provider measurements.
use super::{
    WEEK,
    bill::Duty,
    cost::{Prices, rate},
    ledger::Params,
    planes::{Code, Fixed, TRIANGLES, UNIT, scaled},
    traffic::{SECONDS, Tier, common},
};
use serde_json::{Value, json};

const MIB: u128 = 1 << 20;

#[derive(Clone, Copy)]
struct Mode {
    block: u128,
    cache: bool,
    position_pairs: u128,
    selector_lost: bool,
}

#[derive(Clone, Copy)]
struct Demand {
    nvme: Tier,
    block: Tier,
    object: Tier,
    class: usize,
    mode: Mode,
}

impl Demand {
    fn total(self) -> u128 {
        self.nvme.rate() + self.block.rate() + self.object.rate()
    }
    fn report(self, cap: u128, cloud: bool) -> Value {
        let network = if cloud {
            self.object.rate() + self.block.rate()
        } else {
            self.object.rate()
        };
        let pooled = self.block.rate() + self.object.rate();
        let example = if cloud {
            self.block.lanes(3000, 125)
        } else {
            self.block.lanes(20_000, 500)
        };
        json!({"block_bytes":self.mode.block,"mirror":self.mode.cache,
            "extra_hit_pairs_s":self.mode.position_pairs,"class":self.class,
            "point_selector_reconstructed":self.mode.selector_lost,
            "bps":rate(self.total()),"margin_bps":rate(cap) as i64-rate(self.total()) as i64,
            "nvme":self.nvme.report(),"block":self.block.report(),"object":self.object.report(),
            "block_lanes_example":example,"remote_payload_bps":rate(network),
            "block_plus_object_payload_bps":rate(pooled)})
    }
}

// A pair hitting P can force reconstruction of the selector or one
// body half, not both. Price both assignments before taking the peak.
fn place(p: &Params, f: &Fixed, t: Duty, mode: Mode, object_size: u128, c: usize) -> Demand {
    let (mut nvme, mut block, mut object) =
        common(p, f, c, mode.selector_lost, mode.block, object_size);
    let (index, tape) = (Code::new(1), Code::new(TRIANGLES + 10));
    let req = mode.block;
    let round = |n: u128| if req == 0 { n } else { n.div_ceil(req) * req };
    block.custody(p, index, c, 3 * t.stock, 0);
    let hits = mode.position_pairs * SECONDS;
    object.gets(4 * hits * tape.probes[c], 512);
    let member_bytes = t.stock / t.row.frame.stock;
    block.gets(hits * index.probes[c], round(member_bytes));
    if mode.cache {
        // Optimistic full verified mirror, including a weekly refill.
        nvme.gets(WEEK, t.scan);
        nvme.puts(t.changes, t.bytes);
        nvme.stock(t.stock * UNIT, 0);
        nvme.write(scaled(t.stock, SECONDS));
        block.read(scaled(t.stock, SECONDS));
    } else {
        block.gets(WEEK * index.probes[c], round(t.scan));
    }
    let (ops, width) = if req == 0 {
        (t.changes, t.bytes)
    } else {
        // Concede one block per touched leaf, ignoring overflow.
        ((t.row.frame.g.d + 1) * t.calls, req)
    };
    block.gets(4 * ops, width);
    block.puts(3 * ops, width);
    let demand = Demand {
        nvme,
        block,
        object,
        class: c,
        mode,
    };
    if req == 0 && !mode.cache && hits == 0 {
        let w = t.work();
        let expected = f.without_receipts[29].1[c]
            + f.nav
            + index.retained(p, w.stock)[c]
            + scaled(w.reads * index.probes[c] + w.traffic, SECONDS)
            + tape.retained(p, 96 * f.n)[c]
            + tape.output(96 * WEEK);
        assert_eq!(
            demand.total(),
            expected,
            "media assignment lost a control term"
        );
    }
    demand
}

fn worst(p: &Params, f: &Fixed, t: Duty, mode: Mode, size: u128) -> Demand {
    (0..5)
        .flat_map(|c| {
            [false, true].map(|selector_lost| {
                place(
                    p,
                    f,
                    t,
                    Mode {
                        selector_lost,
                        ..mode
                    },
                    size,
                    c,
                )
            })
        })
        .max_by_key(|r| r.total())
        .unwrap()
}

fn profile(p: &Params, f: &Fixed, t: Duty, cloud: bool) -> Value {
    let (name, block_role, object_role) = if cloud {
        ("AWS", "EBS", "S3")
    } else {
        ("Local", "SSD", "RustFS")
    };
    let mut rows = vec![];
    for block in [0, 512, 4096] {
        for cache in [false, true] {
            if block == 0 && cache {
                continue;
            }
            let mode = Mode {
                block,
                cache,
                position_pairs: 0,
                selector_lost: false,
            };
            let peak = worst(p, f, t, mode, 8 * MIB);
            let repeated = worst(
                p,
                f,
                t,
                Mode {
                    position_pairs: 1801,
                    ..mode
                },
                8 * MIB,
            );
            let mut row = peak.report(f.cap, cloud);
            let loads: Vec<_> = (0..5)
                .flat_map(|c| {
                    [true, false].map(|selector_lost| {
                        place(
                            p,
                            f,
                            t,
                            Mode {
                                selector_lost,
                                ..mode
                            },
                            8 * MIB,
                            c,
                        )
                    })
                })
                .collect();
            let worst_block = loads.iter().max_by_key(|q| q.block.rate()).unwrap();
            let most_ops = loads.iter().max_by_key(|q| q.block.calls()).unwrap();
            let worst_object = loads.iter().max_by_key(|q| q.object.rate()).unwrap();
            let most_gets = loads.iter().max_by_key(|q| q.object.calls()).unwrap();
            row["independent_role_limits"] = json!({
                "block_bps":rate(worst_block.block.rate()),
                "block_rps":most_ops.block.calls().div_ceil(SECONDS),
                "object_bps":rate(worst_object.object.rate()),
                "object_rps":most_gets.object.calls().div_ceil(SECONDS),
                "object_bytes_and_calls":worst_object.object.report()});
            assert!(
                peak.total()
                    <= peak.nvme.rate() + worst_block.block.rate() + worst_object.object.rate()
            );
            row["plus_one_percent_bps"] = json!(rate(repeated.total()));
            row["plus_one_percent_object_requests"] = json!(repeated.object.calls());
            rows.push(row);
        }
    }
    let mode = Mode {
        block: 4096,
        cache: false,
        position_pairs: 0,
        selector_lost: false,
    };
    let object_sizes=[1,4,8,64].map(|mib|{
        let q=worst(p,f,t,mode,mib*MIB);
        json!({"mib":mib,"bytes_per_second":rate(q.object.rate()),"weekly_requests":q.object.calls()})
    });
    json!({"profile":name,"scratch":"NVMe","mutable":block_role,"online_history":object_role,
        "rows":rows,"object_sizes":object_sizes,"monetary_quote":false})
}

pub fn report(p: &Params, f: &Fixed, prices: &Prices, t: Duty) -> Value {
    let pair = [true, false].map(|x| profile(p, f, t, x));
    let a = pair[0]["rows"].as_array().unwrap();
    let b = pair[1]["rows"].as_array().unwrap();
    for (left, right) in a.iter().zip(b) {
        for key in ["bps", "nvme", "block", "object", "plus_one_percent_bps"] {
            assert_eq!(left[key], right[key]);
        }
    }
    let control = prices.exhaustive(p, f, t.work(), 0, 0);
    let extra = prices.exhaustive(p, f, t.work(), 1801, t.stock / t.row.frame.stock);
    let pivot_hits = [0, 1].map(|fetch| {
        let charged = prices.exhaustive(p, f, t.work(), 1801, fetch * 512);
        json!({"membership_sectors":fetch,"bps":rate(charged.total),"layout":charged.report(f.cap)})
    });
    let g = t.row.frame.g;
    let masks = a[0]["bps"].as_u64().unwrap();
    assert!(rate(control.total) <= u128::from(masks));
    let births = [1351u128, 450]
        .into_iter()
        .map(|mix| {
            let old = f.n / 1801 * mix;
            let new = WEEK / 1801 * mix;
            (old + new).div_ceil(g.b) - old.div_ceil(g.b)
        })
        .sum::<u128>();
    let units = [512, 4096].map(|n| {
        let transfer = scaled(n * 7 * births, 604800);
        json!({"unit":n,"extra_bps":rate(transfer),"week_bytes":n*7*births})
    });
    json!({"h":g.h,"b":g.b,"d":g.d,"ordinal_bits":t.position,
        "paths":t.calls,"changed_records":t.changes,"index_bytes":t.stock,
        "min_exposed":control.report(f.cap),"profiles":pair,
        "hit_pair_comparison":pivot_hits,"residual_hit_pairs":extra.report(f.cap),
        "ascending_birth_control":{"leaves":births,"one_block_per_birth":units}})
}
