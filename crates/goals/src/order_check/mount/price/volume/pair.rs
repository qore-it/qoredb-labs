//! D058 paired repair pricing over the verified D057 overlap receipt.
use super::super::plan;
use crate::order_check::Result;
use serde_json::{Value, json};

pub(super) mod deadline;
#[cfg(test)]
mod fixture;
pub(super) mod grouped;
mod price;
mod source;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_edges;

const BUDGET_NS: u128 = 800_000_000;
const URGENT_SECONDS: u128 = 900;
const WEEKLY_SECONDS: u128 = 604_800;
const LAYER_MEMORY: u128 = 32 * 1024 * 1024;
const WATCHES_PER_LAYER: u128 = 16;
const INSTANCES_PER_LAYER: u128 = 2;
const FILES_PER_LAYER: u128 = 6;
const MIN_QUEUE: u128 = 16;
const GUARD_PAGES: u128 = 8320;
const STAGE_EXTRA: u128 = 8192;
const GROUP_SIZES: [u64; 12] = [1, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192];
const SITE_COUNTS: [u64; 10] = [6, 8, 12, 16, 24, 32, 48, 64, 96, 128];

pub(in crate::order_check) struct Sample {
    pub dense: bool,
    pub shared: bool,
    pub total_ns: u64,
    pub cut_ns: u64,
    pub peak_cut_ns: u64,
    pub delivery_ns: u64,
    pub selector_ns: u64,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Window {
    pub total_ns: u128,
    pub cut_ns: u128,
    pub peak_cut_ns: u128,
    pub delivery_ns: u128,
    pub selector_ns: u128,
    pub retire_ns: u128,
}

#[derive(Clone, Copy)]
pub(super) struct Windows {
    pub shared: Window,
    pub serial: Window,
}

#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub watches: u128,
    pub instances: u128,
    pub queue: u128,
    pub files: u128,
}

#[derive(Clone, Copy)]
pub(super) struct BaseReserve {
    pub watches: u128,
    pub instances: u128,
    pub files: u128,
    pub memory: u128,
}

#[derive(Clone, Copy)]
pub(super) struct RateSpec {
    pub q: u128,
    pub traffic_prior: u128,
    pub base: BaseReserve,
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
    pub windows: Windows,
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
        .map_err(|_| crate::order_check::bad("pair result exceeds JSON integer range"))
}

pub(super) fn opt_u64(value: Option<u128>) -> Result<Option<u64>> {
    value.map(to_u64).transpose()
}

fn window_json(window: Window) -> Result<Value> {
    Ok(json!({
        "max_cut_ns": to_u64(window.cut_ns)?,
        "max_peak_cut_ns": to_u64(window.peak_cut_ns)?,
        "max_total_ns": to_u64(window.total_ns)?,
        "max_delivery_ns": to_u64(window.delivery_ns)?,
        "max_selector_ns": to_u64(window.selector_ns)?,
        "max_retire_ns": to_u64(window.retire_ns)?,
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
                "shared": window_json(row.windows.shared)?,
                "serial": window_json(row.windows.serial)?,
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
            "Conditional D058 pair pricing over the complete internally verified D057 overlap receipt: 40 unique rows x 12 sizes g x 2 rates q in input order, validating source fields, reported limits, frontier pin and derived D057 traffic and early headroom.",
            "Samples use the worst total_ns, cut_ns and peak_cut_ns independently per dense profile and shared/serial schedule. shared=true saves floor(q*3*4160/2) B/s from inherited D057 traffic for one fewer selector write/readback over two ready repairs; shared=false and all future or failed work earn no saving.",
            "Pair-lanes=ceil(q*max_total_ns/(2*800000000)); each 900 s and 604800 s deadline uses floor(seconds*800000000/(g*max_total_ns)) whole pairs of groups per lane and ceil(q*seconds/(2*g)) required pairs; required lanes is their maximum with productive pair-lanes, or null if any deadline cannot advance.",
            "Pricing recovers the base reserve from the D057 early variant minus its lanes-based costs, then applies doubled per-lane staging reserves (32 watches, 4 instances, 12 descriptors, 2*32 MiB per site) and 32 B per volume live-token overhead against resident_budget; staging=2*lanes*g*(pack+key+8192).",
            "Cut fit is q*max_cut_ns<=2*800000000; peak_cut_fit separately checks max_peak_cut_ns<=floor(800000000/q) without averaging. Conditional schedule requires inherited D055 fit, D058 traffic, headroom, both deadlines and cut; strict peak intersection, single pair lane and the D057 decision clock are exposed separately.",
            "The selector is occupied from each select call through retirement, not just during the reader pause. selector_fit requires that summed time at the pair rate and the strict peak screen. detached_fit instead stops serialization at the successful new reads, retaining the complete work and scratch on each staging lane. It is hypothetical; retire_lanes is a separate minimum for that work.",
            "Grouped and retry sensitivities require the strict peak screen. Grouping adds ceil(q*G*(g-m)/m) B/s and credits m useful members at both deadlines. A failed member costs 5*guarded_pack+3*(guarded_keys+8320)+4*4160+128*n and forfeits one shared selector saving if applicable. No deployment or independent lane claim.",
        ],
    }))
}
