use super::super::super::plan;
use super::*;
use serde_json::{Value, json};

pub(super) const PACK: u64 = 3_637_248;
pub(super) const KEY_TRUE: u64 = 229_376;
pub(super) const KEY_FALSE: u64 = 163_840;
pub(super) const GUARDED_PACK: u64 = 3_694_080;
pub(super) const RESIDENT: u64 = 2_048_000_000_000;
pub(super) const FREE: u64 = 18_781_130;
pub(super) const LOW_Q: u64 = 105;
pub(super) const HIGH_Q: u64 = 138;
pub(super) const P: u64 = 11;
pub(super) const FLOOR: u64 = 62;
pub(super) const BASE_WATCHES: u64 = 447_476;
pub(super) const BASE_INSTANCES: u64 = 139_759;
pub(super) const BASE_FILES: u64 = 363_401;
pub(super) const BASE_MEMORY: u64 = 1_535_880_031_108;
pub(super) const CONFLICT_RETRY: u64 = 19_248_064;
pub(super) const SPARSE_PREP: u64 = 101_564_330;
pub(super) const SPARSE_SELECTOR: u64 = 6_249_298;
pub(super) const SPARSE_TAIL: u64 = 18_197_292;
pub(super) const SPARSE_CUT: u64 = 3_164_489;
pub(super) const DENSE_PREP: u64 = 115_644_850;
pub(super) const DENSE_SELECTOR: u64 = 7_032_980;
pub(super) const DENSE_TAIL: u64 = 15_198_976;
pub(super) const DENSE_CUT: u64 = 3_081_319;
pub(super) const LIMIT_WATCHES: u64 = 524_288;
pub(super) const LIMIT_INSTANCES: u64 = 524_288;
pub(super) const LIMIT_QUEUE: u64 = 16_384;
pub(super) const LIMIT_FILES: u64 = 524_288;

fn event(prep: u64, selector: u64, tail: u64, cut: u64) -> Value {
    json!({
        "foreground_ns": prep + selector,
        "selector_ns": selector,
        "occupied_ns": selector + tail,
        "cut_ns": cut,
    })
}

fn history(dense: bool, prep: u64, selector: u64, tail: u64, cut: u64) -> Value {
    json!({
        "dense": dense,
        "arms": [
            {"queued": false},
            {"queued": true, "windows": [{"events": [event(prep, selector, tail, cut)]}]},
        ],
    })
}

fn queued() -> Value {
    json!({
        "required_lanes": P,
        "resources_fit": true,
        "deadlines_fit": true,
        "cut_fit": true,
        "selector_fit": true,
        "workers_fit": true,
        "free_after_bps": FREE,
        "grouped": {"min_members": FLOOR},
        "headroom_watches": BASE_WATCHES,
        "headroom_instances": BASE_INSTANCES,
        "headroom_files": BASE_FILES,
        "headroom_memory": BASE_MEMORY,
    })
}

fn rate(q: u64) -> Value {
    json!({
        "q": q,
        "conflict_retry_bytes": CONFLICT_RETRY,
        "modes": {"queued": queued()},
    })
}

fn case(size: u64) -> Value {
    json!({
        "size": size,
        "clock_fit": false,
        "rates": {"low": rate(LOW_Q), "high": rate(HIGH_Q)},
    })
}

pub(super) fn receipt() -> Value {
    let guarded = u64::try_from(plan::guarded(u128::from(PACK)).unwrap()).unwrap();
    let mut rows = Vec::new();
    for dense in [false, true] {
        let key = if dense { KEY_TRUE } else { KEY_FALSE };
        for pb in [2u64, 10] {
            for n in SITE_COUNTS {
                rows.push(json!({
                    "dense": dense,
                    "pb": pb,
                    "n": n,
                    "k": 3,
                    "pack_bytes": PACK,
                    "key_bytes": key,
                    "guarded_pack_bytes": guarded,
                    "resident_budget": RESIDENT,
                    "low_repairs_per_s": LOW_Q,
                    "high_repairs_per_s": HIGH_Q,
                    "cases": GROUP_SIZES.iter().map(|&size| case(size)).collect::<Vec<_>>(),
                }));
            }
        }
    }
    json!({
        "schema": "qoredb-goals/verify-retire/v1",
        "verified": true,
        "qualification": "none",
        "histories": [
            history(false, SPARSE_PREP, SPARSE_SELECTOR, SPARSE_TAIL, SPARSE_CUT),
            history(true, DENSE_PREP, DENSE_SELECTOR, DENSE_TAIL, DENSE_CUT),
        ],
        "capacity": {
            "conditional": true,
            "device_ns": 646_641,
            "frontier_sha256": plan::PIN,
            "limits": {
                "watches": LIMIT_WATCHES,
                "instances": LIMIT_INSTANCES,
                "queue": LIMIT_QUEUE,
                "files": LIMIT_FILES,
            },
            "rows": rows,
        },
    })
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

pub(super) fn rate_mut<'a>(row: &'a mut Value, size: u64, which: &str) -> &'a mut Value {
    &mut case_mut(row, size)["rates"][which]
}

pub(super) fn queued_mut<'a>(row: &'a mut Value, size: u64, which: &str) -> &'a mut Value {
    &mut rate_mut(row, size, which)["modes"]["queued"]
}

pub(super) fn anchor_out<'a>(out: &'a Value, rate: &str) -> &'a Value {
    out["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            r["dense"].as_bool() == Some(true)
                && r["pb"].as_u64() == Some(2)
                && r["n"].as_u64() == Some(128)
                && r["g"].as_u64() == Some(64)
                && r["rate"].as_str() == Some(rate)
        })
        .unwrap()
}
