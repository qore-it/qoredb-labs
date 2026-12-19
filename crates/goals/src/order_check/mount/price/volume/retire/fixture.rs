use super::super::super::plan;
use super::deadline;
use super::*;
use serde_json::{Value, json};

pub(super) const PACK: u64 = 3_637_248;
pub(super) const KEY_TRUE: u64 = 229_376;
pub(super) const KEY_FALSE: u64 = 163_840;
pub(super) const RESIDENT: u64 = 2_048_000_000_000;
pub(super) const FREE: u64 = 113_817_866;
pub(super) const LOW_Q: u64 = 105;
pub(super) const HIGH_Q: u64 = 138;
const BASE_WATCHES: u64 = 447_060;
const BASE_INSTANCES: u64 = 139_707;
const BASE_FILES: u64 = 363_237;
const BASE_MEMORY: u64 = 1_433_999_018_372;
pub(super) const ANCHOR_CUT: u64 = 5_797_101;
pub(super) const ANCHOR_SELECTOR: u64 = 11_594_202;
pub(super) const ANCHOR_CLEANUP: u64 = 7_036_000;
pub(super) const ANCHOR_OCCUPIED: u64 = 23_188_405;
pub(super) const ANCHOR_FOREGROUND: u64 = 11_594_202;
pub(super) const ANCHOR_TOTAL: u64 = 23_188_405;

fn guarded(bytes: u64) -> u64 {
    (u128::from(bytes) * 4160).div_ceil(4096) as u64
}

fn opt(value: Option<u128>) -> Value {
    match value {
        Some(x) => json!(u64::try_from(x).unwrap()),
        None => Value::Null,
    }
}

pub(super) fn find_row(out: &Value, dense: bool, pb: u64, n: u64) -> &Value {
    out["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            r["dense"].as_bool() == Some(dense)
                && r["pb"].as_u64() == Some(pb)
                && r["n"].as_u64() == Some(n)
        })
        .unwrap()
}

pub(super) fn find_case(out: &Value, dense: bool, pb: u64, n: u64, size: u64) -> &Value {
    find_row(out, dense, pb, n)["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["size"].as_u64() == Some(size))
        .unwrap()
}

pub(super) fn variant<'a>(
    out: &'a Value,
    dense: bool,
    pb: u64,
    n: u64,
    size: u64,
    rate: &str,
    mode: &str,
) -> &'a Value {
    &find_case(out, dense, pb, n, size)["rates"][rate]["modes"][mode]
}

pub(super) fn row_mut(receipt: &mut Value, dense: bool, pb: u64, n: u64) -> &mut Value {
    receipt["capacity"]["rows"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| {
            r["dense"].as_bool() == Some(dense)
                && r["pb"].as_u64() == Some(pb)
                && r["n"].as_u64() == Some(n)
        })
        .unwrap()
}

pub(super) fn case_mut(row: &mut Value, size: u64) -> &mut Value {
    row["cases"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["size"].as_u64() == Some(size))
        .unwrap()
}

pub(super) fn base_sample(dense: bool, queued: bool) -> Sample {
    Sample {
        dense,
        queued,
        cut_ns: 1_000_000,
        selector_ns: 2_000_000,
        cleanup_ns: 1_000_000,
        occupied_ns: 6_000_000,
        foreground_ns: 4_000_000,
        total_ns: 8_000_000,
    }
}

pub(super) fn anchor_sample(dense: bool, queued: bool) -> Sample {
    Sample {
        dense,
        queued,
        cut_ns: ANCHOR_CUT,
        selector_ns: ANCHOR_SELECTOR,
        cleanup_ns: ANCHOR_CLEANUP,
        occupied_ns: ANCHOR_OCCUPIED,
        foreground_ns: ANCHOR_FOREGROUND,
        total_ns: ANCHOR_TOTAL,
    }
}

pub(super) fn samples() -> Vec<Sample> {
    vec![
        base_sample(false, false),
        base_sample(false, true),
        anchor_sample(true, false),
        anchor_sample(true, true),
    ]
}

pub(super) fn custom(change: impl FnOnce(&mut Sample)) -> Vec<Sample> {
    let mut out = samples();
    change(out.iter_mut().find(|s| s.dense && !s.queued).unwrap());
    out
}

struct RowCtx {
    n: u64,
    volumes: u64,
    pack: u128,
    key: u128,
    guarded_pack: u128,
    guarded_keys: u128,
    resident: u128,
    limits: Limits,
    full_retry: u128,
    total: u64,
    cut: u64,
    peak: u64,
    delivery: u64,
    selector: u64,
    retire: u64,
}

fn shared_variant(
    q: u128,
    g: u128,
    free: u128,
    ctx: &RowCtx,
    inherited: u128,
    saving: u128,
) -> Value {
    let traffic = inherited - saving;
    let traffic_fit = traffic <= free;
    let free_after = free.checked_sub(traffic);
    let total = u128::from(ctx.total);
    let productive = (q * total).div_ceil(2 * BUDGET_NS);
    let urgent = deadline::part(q, g, total, URGENT_SECONDS).unwrap();
    let weekly = deadline::part(q, g, total, WEEKLY_SECONDS).unwrap();
    let required = deadline::required(productive, &urgent, &weekly);
    let urgent_fit = match required {
        Some(lanes) => deadline::fits(&urgent, lanes, q, URGENT_SECONDS, g).unwrap(),
        None => false,
    };
    let weekly_fit = match required {
        Some(lanes) => deadline::fits(&weekly, lanes, q, WEEKLY_SECONDS, g).unwrap(),
        None => false,
    };
    let cut_fit = q * u128::from(ctx.cut) <= 2 * BUDGET_NS;
    let peak_fit = u128::from(ctx.peak) <= BUDGET_NS / q;
    let (hw, hi, hf, hq, hm, stage, limits_fit, memory_fit, headroom_fit) = match required {
        Some(lanes) => {
            let w = u128::from(BASE_WATCHES) + LANE_WATCHES * lanes;
            let i = u128::from(BASE_INSTANCES) + LANE_INSTANCES * lanes;
            let f = u128::from(BASE_FILES) + LANE_FILES * lanes;
            let qlen = w.div_ceil(i).max(MIN_QUEUE);
            let m = u128::from(BASE_MEMORY)
                + u128::from(ctx.n) * (2 * LAYER_MEMORY) * lanes
                + 32 * u128::from(ctx.volumes);
            let lf = w <= ctx.limits.watches
                && i <= ctx.limits.instances
                && f <= ctx.limits.files
                && qlen <= ctx.limits.queue;
            let mf = m <= ctx.resident;
            let st = 2 * lanes * g * (ctx.pack + ctx.key + STAGE_EXTRA);
            (
                Some(w),
                Some(i),
                Some(f),
                Some(qlen),
                Some(m),
                Some(st),
                lf,
                mf,
                lf && mf,
            )
        }
        None => (None, None, None, None, None, None, false, false, false),
    };
    let resources_fit = traffic_fit && headroom_fit;
    let schedule_fit = resources_fit && cut_fit && urgent_fit && weekly_fit;
    let strict = schedule_fit && peak_fit;
    json!({
        "traffic_bps": u64::try_from(traffic).unwrap(),
        "traffic_fit": traffic_fit,
        "free_after_bps": opt(free_after),
        "productive_pair_lanes": u64::try_from(productive).unwrap(),
        "required_lanes": opt(required),
        "cut_fit": cut_fit,
        "peak_cut_fit": peak_fit,
        "strict_peak_intersection": strict,
        "headroom_watches": opt(hw),
        "headroom_instances": opt(hi),
        "headroom_files": opt(hf),
        "headroom_queue": opt(hq),
        "headroom_memory": opt(hm),
        "headroom_limits_fit": limits_fit,
        "headroom_memory_fit": memory_fit,
        "headroom_fit": headroom_fit,
        "private_staging_bytes": opt(stage),
        "resources_fit": resources_fit,
        "schedule_fit": schedule_fit,
        "deadline": {
            "pairs_per_lane_900": u64::try_from(urgent.pairs_per_lane).unwrap(),
            "lanes_900": opt(urgent.lanes),
            "fit_900": urgent_fit,
            "pairs_per_lane_week": u64::try_from(weekly.pairs_per_lane).unwrap(),
            "lanes_week": opt(weekly.lanes),
            "fit_week": weekly_fit,
        },
    })
}

fn rate_json(q: u64, g: u128, free: u128, ctx: &RowCtx) -> Value {
    let q = u128::from(q);
    let event = 4 * (ctx.guarded_pack - ctx.pack) + 2 * GUARD_PAGES;
    let live = q * event;
    let book = ctx.guarded_keys + GUARD_PAGES;
    let donor = (9 * q * book).div_ceil(5);
    let added = donor + GUARD_PAGES * q;
    let inherited = live + added;
    let saving = (q * 3 * 4160) / 2;
    let shared = shared_variant(q, g, free, ctx, inherited, saving);
    json!({
        "q": u64::try_from(q).unwrap(),
        "inherited_traffic_bps": u64::try_from(inherited).unwrap(),
        "selector_saving_bps": u64::try_from(saving).unwrap(),
        "max_permitted_cut_ns": u64::try_from((2 * BUDGET_NS) / q).unwrap(),
        "max_permitted_peak_cut_ns": u64::try_from(BUDGET_NS / q).unwrap(),
        "pairs_needed_900": u64::try_from((q * URGENT_SECONDS).div_ceil(2 * g)).unwrap(),
        "pairs_needed_week": u64::try_from((q * WEEKLY_SECONDS).div_ceil(2 * g)).unwrap(),
        "conflict_extra_bps": u64::try_from((q * ctx.full_retry).div_ceil(2)).unwrap(),
        "modes": {"shared": shared, "serial": {}},
    })
}

fn window_json(ctx: &RowCtx) -> Value {
    json!({
        "max_cut_ns": ctx.cut,
        "max_peak_cut_ns": ctx.peak,
        "max_delivery_ns": ctx.delivery,
        "max_selector_ns": ctx.selector,
        "max_retire_ns": ctx.retire,
        "max_total_ns": ctx.total,
    })
}

pub(super) fn receipt_with_limit(watches: u64) -> Value {
    let limits = Limits {
        watches: u128::from(watches),
        instances: 524_288,
        queue: 16_384,
        files: 524_288,
    };
    let mut rows = Vec::new();
    for dense in [false, true] {
        let key = u128::from(if dense { KEY_TRUE } else { KEY_FALSE });
        let pack = u128::from(PACK);
        let guarded_pack = u128::from(guarded(PACK));
        let guarded_keys = u128::from(guarded(key as u64));
        let (total, cut, peak, delivery, selector, retire) = if dense {
            (
                122_385_691,
                3_488_863,
                3_488_863,
                7_035_857,
                22_662_396,
                16_544_543,
            )
        } else {
            (
                100_000_000,
                1_000_000,
                500_000,
                2_000_000,
                3_000_000,
                1_000_000,
            )
        };
        for pb in [2u64, 10] {
            for n in SITE_COUNTS {
                let volumes = if pb == 2 { 228_894_480 } else { 1_148_444_857 };
                let full_retry = 5 * guarded_pack
                    + 3 * (guarded_keys + GUARD_PAGES)
                    + 4 * 4160
                    + 128 * u128::from(n);
                let ctx = RowCtx {
                    n,
                    volumes,
                    pack,
                    key,
                    guarded_pack,
                    guarded_keys,
                    resident: u128::from(RESIDENT),
                    limits,
                    full_retry,
                    total,
                    cut,
                    peak,
                    delivery,
                    selector,
                    retire,
                };
                let cases: Vec<Value> = GROUP_SIZES
                    .iter()
                    .map(|&size| {
                        let g = u128::from(size);
                        json!({
                            "size": size,
                            "d055_resources_fit": true,
                            "free_bps": FREE,
                            "clock_fit": false,
                            "rates": {
                                "low": rate_json(LOW_Q, g, u128::from(FREE), &ctx),
                                "high": rate_json(HIGH_Q, g, u128::from(FREE), &ctx),
                            },
                        })
                    })
                    .collect();
                let window = window_json(&ctx);
                rows.push(json!({
                    "dense": dense,
                    "pb": pb,
                    "n": n,
                    "k": 3,
                    "volumes": volumes,
                    "pack_bytes": PACK,
                    "key_bytes": key as u64,
                    "guarded_pack_bytes": guarded_pack as u64,
                    "guarded_keys_bytes": guarded_keys as u64,
                    "resident_budget": RESIDENT,
                    "low_repairs_per_s": LOW_Q,
                    "high_repairs_per_s": HIGH_Q,
                    "full_retry_bytes": u64::try_from(full_retry).unwrap(),
                    "modes": {"shared": window, "serial": window},
                    "cases": cases,
                }));
            }
        }
    }
    json!({
        "schema": "qoredb-goals/verify-pair/v1",
        "verified": true,
        "qualification": "none",
        "capacity": {
            "conditional": true,
            "device_ns": 646_641,
            "frontier_sha256": plan::PIN,
            "limits": {
                "watches": watches,
                "instances": 524_288,
                "queue": 16_384,
                "files": 524_288,
            },
            "rows": rows,
        },
    })
}

pub(super) fn receipt() -> Value {
    receipt_with_limit(524_288)
}
