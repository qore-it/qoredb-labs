use super::super::super::plan;
use super::*;
use serde_json::{Value, json};

pub(super) const PACK: u64 = 3_637_248;
pub(super) const KEY_TRUE: u64 = 229_376;
pub(super) const KEY_FALSE: u64 = 163_840;
pub(super) const RESIDENT: u64 = 2_048_000_000_000;
pub(super) const FREE: u64 = 113_817_866;
pub(super) const BASE_WATCHES: u64 = 447_060;
pub(super) const BASE_INSTANCES: u64 = 139_707;
pub(super) const BASE_FILES: u64 = 363_237;
pub(super) const BASE_MEMORY: u64 = 1_433_999_018_372;
pub(super) const EARLY_CUT: u64 = 3_505_221;
pub(super) const EARLY_TOTAL: u64 = 102_756_687;
pub(super) const LOW_Q: u64 = 105;
pub(super) const HIGH_Q: u64 = 138;

pub(super) fn guarded(bytes: u64) -> u64 {
    (u128::from(bytes) * 4160).div_ceil(4096) as u64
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

pub(super) fn samples() -> Vec<Sample> {
    vec![
        Sample {
            dense: false,
            shared: true,
            total_ns: 4_000_000,
            cut_ns: 1_000_000,
            peak_cut_ns: 500_000,
            delivery_ns: 1_500_000,
            selector_ns: 2_000_000,
        },
        Sample {
            dense: false,
            shared: false,
            total_ns: 8_000_000,
            cut_ns: 2_000_000,
            peak_cut_ns: 1_000_000,
            delivery_ns: 3_000_000,
            selector_ns: 4_000_000,
        },
        Sample {
            dense: true,
            shared: true,
            total_ns: EARLY_TOTAL,
            cut_ns: EARLY_CUT,
            peak_cut_ns: EARLY_CUT,
            delivery_ns: 5_000_000,
            selector_ns: 7_000_000,
        },
        Sample {
            dense: true,
            shared: false,
            total_ns: EARLY_TOTAL,
            cut_ns: 2 * EARLY_CUT,
            peak_cut_ns: EARLY_CUT,
            delivery_ns: 9_000_000,
            selector_ns: 11_000_000,
        },
    ]
}

pub(super) fn custom(
    dense: bool,
    shared: bool,
    total_ns: u64,
    cut_ns: u64,
    peak_cut_ns: u64,
) -> Vec<Sample> {
    let mut out = Vec::new();
    for d in [false, true] {
        for s in [false, true] {
            let (total, cut, peak) = if d == dense && s == shared {
                (total_ns, cut_ns, peak_cut_ns)
            } else {
                (2, 1, 1)
            };
            out.push(Sample {
                dense: d,
                shared: s,
                total_ns: total,
                cut_ns: cut,
                peak_cut_ns: peak,
                delivery_ns: cut,
                selector_ns: cut,
            });
        }
    }
    out
}

fn rate_json(q: u64, n: u64, guarded_pack: u64, guarded_keys: u64, early_total: u64) -> Value {
    let event = 4 * (guarded_pack - PACK) + 2 * 8320;
    let live = q * event;
    let book = u128::from(guarded_keys) + 8320;
    let donor = (9u128 * u128::from(q) * book).div_ceil(5) as u64;
    let added = donor + 8320 * q;
    let traffic = live + added;
    let lanes = (u128::from(q) * u128::from(early_total)).div_ceil(800_000_000) as u64;
    let watches = BASE_WATCHES + 16 * lanes;
    let instances = BASE_INSTANCES + 2 * lanes;
    let files = BASE_FILES + 6 * lanes;
    let queue = watches.div_ceil(instances).max(16);
    let memory = u128::from(BASE_MEMORY) + u128::from(n) * u128::from(lanes) * 32 * 1024 * 1024;
    json!({
        "q": q,
        "live_bps": live,
        "added_bps": added,
        "traffic_bps": traffic,
        "traffic_fit": traffic <= FREE,
        "modes": {
            "early": {
                "lanes": lanes,
                "headroom_watches": watches,
                "headroom_instances": instances,
                "headroom_files": files,
                "headroom_queue": queue,
                "headroom_memory": memory as u64,
                "headroom_fit": true,
            }
        }
    })
}

fn case_json(size: u64, n: u64, guarded_pack: u64, guarded_keys: u64, early_total: u64) -> Value {
    json!({
        "size": size,
        "d055_resources_fit": true,
        "free_bps": FREE,
        "clock_fit": false,
        "rates": {
            "low": rate_json(LOW_Q, n, guarded_pack, guarded_keys, early_total),
            "high": rate_json(HIGH_Q, n, guarded_pack, guarded_keys, early_total),
        },
    })
}

pub(super) fn receipt() -> Value {
    let mut rows = Vec::new();
    for dense in [false, true] {
        let key = if dense { KEY_TRUE } else { KEY_FALSE };
        let guarded_pack = guarded(PACK);
        let guarded_keys = guarded(key);
        let (early_cut, early_total, late_cut, late_total) = if dense {
            (3_505_221, 102_756_687, 17_844_770, 100_000_901)
        } else {
            (3_738_773, 98_542_575, 17_090_731, 99_154_851)
        };
        for n in SITE_COUNTS {
            for pb in [2u64, 10] {
                let volumes = if pb == 2 { 228_894_480 } else { 1_148_444_857 };
                let cases: Vec<Value> = GROUP_SIZES
                    .iter()
                    .map(|&size| case_json(size, n, guarded_pack, guarded_keys, early_total))
                    .collect();
                rows.push(json!({
                    "dense": dense,
                    "pb": pb,
                    "n": n,
                    "k": 3,
                    "volumes": volumes,
                    "pack_bytes": PACK,
                    "key_bytes": key,
                    "guarded_pack_bytes": guarded_pack,
                    "guarded_keys_bytes": guarded_keys,
                    "resident_budget": RESIDENT,
                    "low_repairs_per_s": LOW_Q,
                    "high_repairs_per_s": HIGH_Q,
                    "modes": {
                        "early": {"max_cut_ns": early_cut, "max_total_ns": early_total},
                        "late": {"max_cut_ns": late_cut, "max_total_ns": late_total},
                    },
                    "cases": cases,
                }));
            }
        }
    }
    json!({
        "schema": "qoredb-goals/verify-overlap/v1",
        "verified": true,
        "qualification": "none",
        "capacity": {
            "conditional": true,
            "device_ns": 646_641,
            "frontier_sha256": plan::PIN,
            "limits": {
                "watches": 524_288,
                "instances": 524_288,
                "queue": 16_384,
                "files": 524_288,
            },
            "rows": rows,
        },
    })
}
