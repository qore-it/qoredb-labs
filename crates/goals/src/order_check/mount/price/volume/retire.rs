//! D059 conditional retirement pricing over the internally verified D058 pair receipt.
use super::super::plan;
use crate::order_check::Result;
use serde_json::{Value, json};

use super::pair::{deadline, grouped};
#[cfg(test)]
mod fixture;
mod price;
mod prior;
mod source;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_edges;

const BUDGET_NS: u128 = 800_000_000;
const URGENT_SECONDS: u128 = 900;
const WEEKLY_SECONDS: u128 = 604_800;
const MIN_QUEUE: u128 = 16;
const GUARD_PAGES: u128 = 8320;
const STAGE_EXTRA: u128 = 8192;
const LAYER_MEMORY: u128 = 32 * 1024 * 1024;
const LANE_WATCHES: u128 = 32;
const LANE_INSTANCES: u128 = 4;
const LANE_FILES: u128 = 12;
const GROUP_SIZES: [u64; 12] = [1, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192];
const SITE_COUNTS: [u64; 10] = [6, 8, 12, 16, 24, 32, 48, 64, 96, 128];

pub(in crate::order_check) struct Sample {
    pub dense: bool,
    pub queued: bool,
    pub cut_ns: u64,
    pub selector_ns: u64,
    pub cleanup_ns: u64,
    pub occupied_ns: u64,
    pub foreground_ns: u64,
    pub total_ns: u64,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Window {
    pub cut_ns: u128,
    pub selector_ns: u128,
    pub cleanup_ns: u128,
    pub occupied_ns: u128,
    pub foreground_ns: u128,
    pub total_ns: u128,
}

#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub watches: u128,
    pub instances: u128,
    pub queue: u128,
    pub files: u128,
}

#[derive(Clone, Copy)]
pub(super) struct PriorHeadroom {
    pub watches: u128,
    pub instances: u128,
    pub files: u128,
    pub memory: u128,
}

#[derive(Clone, Copy)]
pub(super) struct RateSpec {
    pub q: u128,
    pub traffic: u128,
    pub selector_saving: u128,
    pub prior_lanes: Option<u128>,
    pub inherited: bool,
    pub headroom: Option<PriorHeadroom>,
}

pub(super) struct CaseInfo {
    pub size: u64,
    pub g: u128,
    pub inherited: bool,
    pub clock: bool,
    pub free: Option<u128>,
    pub low: RateSpec,
    pub high: RateSpec,
}

pub(super) struct RowInfo {
    pub dense: bool,
    pub pb: u64,
    pub n: u64,
    pub volumes: u64,
    pub pack: u128,
    pub key: u128,
    pub guarded_pack: u128,
    pub guarded_keys: u128,
    pub resident: u128,
    pub low: u64,
    pub high: u64,
    pub full_retry: u128,
    pub windows: [Window; 2],
    pub limits: Limits,
    pub cases: Vec<CaseInfo>,
}

pub(super) struct Source {
    pub device: u64,
    pub limits: Limits,
    pub rows: Vec<RowInfo>,
}

pub(super) fn to_u64(value: u128) -> Result<u64> {
    u64::try_from(value)
        .map_err(|_| crate::order_check::bad("retirement result exceeds JSON integer range"))
}

pub(super) fn opt_u64(value: Option<u128>) -> Result<Option<u64>> {
    value.map(to_u64).transpose()
}

fn window_json(window: Window) -> Result<Value> {
    Ok(json!({
        "max_cut_ns": to_u64(window.cut_ns)?,
        "max_selector_ns": to_u64(window.selector_ns)?,
        "max_cleanup_ns": to_u64(window.cleanup_ns)?,
        "max_occupied_ns": to_u64(window.occupied_ns)?,
        "max_foreground_ns": to_u64(window.foreground_ns)?,
        "max_total_ns": to_u64(window.total_ns)?,
    }))
}

pub(in crate::order_check) fn compare(prior: &Value, samples: &[Sample]) -> Result<Value> {
    let source = source::parse(prior, samples)?;
    let mut rows = Vec::with_capacity(source.rows.len());
    for row in &source.rows {
        let mut cases = Vec::with_capacity(row.cases.len());
        for case in &row.cases {
            let low = price::rate(row, case, &case.low)?;
            let high = price::rate(row, case, &case.high)?;
            cases.push(json!({
                "size": case.size,
                "d055_resources_fit": case.inherited,
                "free_bps": opt_u64(case.free)?,
                "clock_fit": case.clock,
                "rates": {"low": low, "high": high},
            }));
        }
        rows.push(json!({
            "dense": row.dense,
            "pb": row.pb,
            "n": row.n,
            "k": 3,
            "volumes": row.volumes,
            "pack_bytes": to_u64(row.pack)?,
            "key_bytes": to_u64(row.key)?,
            "guarded_pack_bytes": to_u64(row.guarded_pack)?,
            "guarded_keys_bytes": to_u64(row.guarded_keys)?,
            "resident_budget": to_u64(row.resident)?,
            "low_repairs_per_s": row.low,
            "high_repairs_per_s": row.high,
            "full_retry_bytes": to_u64(row.full_retry)?,
            "modes": {
                "inline": window_json(row.windows[0])?,
                "queued": window_json(row.windows[1])?,
            },
            "cases": cases,
        }));
    }
    Ok(json!({
        "rows": rows,
        "device_ns": source.device,
        "frontier_sha256": plan::PIN,
        "conditional": true,
        "limits": {
            "watches": to_u64(source.limits.watches)?,
            "instances": to_u64(source.limits.instances)?,
            "queue": to_u64(source.limits.queue)?,
            "files": to_u64(source.limits.files)?,
        },
        "assumptions": [
            "Conditional D059 retirement pricing over the internally verified D058 pair receipt: 40 unique rows x 12 sizes g x 2 rates q in input order. D058 shared strict_peak_intersection, case free_bps/clock_fit, shared traffic_bps and required_lanes are inherited; D058 selector_fit is not used.",
            "Samples take independent maxima per dense profile and inline/queued mode, requiring all >0 and cut<=selector<=foreground<=total, selector<=occupied<=total and cleanup<=occupied. Both modes retain D058 shared traffic including its selector saving and add q*2*4160 B/s for two guarded capture/metadata pages per repaired role.",
            "B=800000000 ns/s. Cut fits q*cut<=B and selector fits q*selector<=2B. Min workers=ceil(q*cleanup/(2B)); min credits=ceil(q*occupied/(2B)) where occupied spans selector entry through cleanup settlement including dispatch. Both are capped at 2; one stalled credit needs min credits<=1; remaining stall ns=(4B-q*occupied)/q is reported only when two credits fit. Prebooked reserve ceil(q*total/(2B))<=2 and single preparer q*foreground<=2B are stricter separate checks.",
            "Foreground reprices productive pair lanes ceil(q*foreground/(2B)) and whole-group 900 s and 604800 s deadline lanes per D058, taking the maximum with inherited D058 required_lanes; no deadline or infeasible prior leaves lanes null without resource credit. Headroom adds lanes beyond D058 at 32 watches, 4 instances, 12 descriptors and 64 MiB*n per site plus two outstanding pair claims of 32 watches, 4 instances, 16 descriptors and 256 KiB*n each against unchanged D058 limits, queue>=16; scratch=2*(lanes+2)*g*(pack+key+8192).",
            "Conflict retry costs D058 full_retry + 2*4160 + 3*4160 lost shared saving and prices retries per million useful repairs from residual. Minimum already-due group members, combining traffic and both whole deadlines at provisioned lanes with its neighbour, earn no dispersed credit when resources fail. Optimistic availability of conflict-free preparations and credit booked at selection is modelled, not proof.",
        ],
    }))
}
