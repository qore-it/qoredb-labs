//! D057 resource screen for standby versus exclusion repair overlap over D056.
use super::super::plan::{self, add, ceil_div, mul, sub};
use crate::order_check::{Result, bad, require};
use serde_json::{Value, json};
use std::collections::BTreeSet;
mod whole;
use whole::Headroom;

const BUDGET_NS: u128 = 800_000_000;
const URGENT_SECONDS: u128 = 900;
const WEEKLY_SECONDS: u128 = 604_800;
const URGENT_DEADLINE_NS: u128 = 900_000_000_000;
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
    pub early: bool,
    pub cut_ns: u64,
    pub total_ns: u64,
}

#[derive(Clone, Copy)]
struct Limits {
    watches: u128,
    instances: u128,
    queue: u128,
    files: u128,
}

#[derive(Clone, Copy, Default)]
struct Window {
    cut_ns: u128,
    total_ns: u128,
}

#[derive(Clone, Copy)]
struct Windows {
    early: Window,
    late: Window,
}

#[derive(Clone, Copy)]
struct RowInfo {
    dense: bool,
    pb: u64,
    n: u64,
    k: u64,
    volumes: u64,
    pack: u128,
    key: u128,
    guarded_pack: u128,
    guarded_keys: u128,
    resident: u128,
    low: u128,
    high: u128,
    live_low: u128,
    live_high: u128,
    windows: Windows,
    limits: Limits,
}

#[derive(Clone, Copy)]
struct CaseInfo {
    size: u64,
    g: u128,
    d055: bool,
    clock: bool,
    free: Option<u128>,
    watches: u128,
    instances: u128,
    files: u128,
    memory: u128,
}

fn to_u64(value: u128) -> Result<u64> {
    u64::try_from(value).map_err(|_| bad("overlap result exceeds JSON integer range"))
}

fn opt_u64(value: Option<u128>) -> Result<Option<u64>> {
    value.map(to_u64).transpose()
}

fn field(v: &Value, key: &str) -> Result<u64> {
    let n = v
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("missing unsigned overlap field"))?;
    require(n > 0, "zero overlap field")?;
    Ok(n)
}

fn optional(v: &Value, key: &str) -> Result<Option<u64>> {
    match v.get(key) {
        Some(x) if x.is_null() => Ok(None),
        Some(x) => x
            .as_u64()
            .map(Some)
            .ok_or_else(|| bad("expected unsigned overlap field")),
        None => Err(bad("missing overlap field")),
    }
}

fn flag(v: &Value, key: &str) -> Result<bool> {
    v.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing overlap boolean"))
}

fn object<'a>(v: &'a Value, key: &str) -> Result<&'a Value> {
    v.get(key)
        .filter(|x| x.is_object())
        .ok_or_else(|| bad("missing overlap object"))
}

fn array<'a>(v: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    v.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing overlap array"))
}

fn max_windows(samples: &[Sample]) -> Result<[[Window; 2]; 2]> {
    let mut out = [[Window::default(); 2]; 2];
    for sample in samples {
        let cut_ns = u128::from(sample.cut_ns);
        let total_ns = u128::from(sample.total_ns);
        require(
            cut_ns > 0 && total_ns > 0 && cut_ns <= total_ns,
            "bad sample window",
        )?;
        let cell = &mut out[sample.dense as usize][sample.early as usize];
        cell.cut_ns = cell.cut_ns.max(cut_ns);
        cell.total_ns = cell.total_ns.max(total_ns);
    }
    require(
        out.iter().flatten().all(|w| w.cut_ns > 0),
        "missing overlap sample profile or mode",
    )?;
    Ok(out)
}

fn traffic(q: u128, live: u128, guarded_keys: u128) -> Result<(u128, u128)> {
    require(q > 0, "zero overlap repair rate")?;
    let book = add(guarded_keys, GUARD_PAGES)?;
    let shared = ceil_div(mul(mul(9, q)?, book)?, 5)?;
    let added = add(shared, mul(GUARD_PAGES, q)?)?;
    Ok((added, add(live, added)?))
}

fn group_extra(q: u128, guarded_pack: u128, g: u128, m: u128) -> Result<u128> {
    require(m > 0 && m <= g, "invalid grouped member count")?;
    ceil_div(mul(mul(q, guarded_pack)?, sub(g, m)?)?, m)
}

fn grouped(
    row: &RowInfo,
    case: &CaseInfo,
    q: u128,
    free: Option<u128>,
    traffic: u128,
    resources_fit: bool,
    dispersed_extra: u128,
) -> Result<Value> {
    let dispersed_total = add(traffic, dispersed_extra)?;
    let dispersed_fit = resources_fit && free.is_some_and(|room| dispersed_total <= room);
    let (m, extra, after, nm, nxe, nf) = if resources_fit {
        let fits = |m: u128| -> Result<bool> {
            let extra = group_extra(q, row.guarded_pack, case.g, m)?;
            let total = add(traffic, extra)?;
            Ok(free.is_some_and(|room| total <= room))
        };
        let mut lo = 1u128;
        let mut hi = case.g;
        require(fits(hi)?, "missing grouped ceiling")?;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if fits(mid)? {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        let extra = group_extra(q, row.guarded_pack, case.g, lo)?;
        let total = add(traffic, extra)?;
        let after = free.and_then(|room| room.checked_sub(total));
        let (nm, ne, nf) = if lo > 1 {
            let nm = lo - 1;
            let ne = group_extra(q, row.guarded_pack, case.g, nm)?;
            let nf = fits(nm)?;
            require(!nf, "grouped neighbor also fits")?;
            (Some(nm), Some(ne), Some(nf))
        } else {
            (None, None, None)
        };
        (Some(lo), Some(extra), after, nm, ne, nf)
    } else {
        (None, None, None, None, None, None)
    };
    Ok(json!({
        "min_members": opt_u64(m)?,
        "extra_bps": opt_u64(extra)?,
        "free_after_bps": opt_u64(after)?,
        "neighbor_members": opt_u64(nm)?,
        "neighbor_extra_bps": opt_u64(nxe)?,
        "neighbor_fit": nf,
        "dispersed_fit": dispersed_fit,
    }))
}

fn deadline(q: u128, lanes: u128, size: u64, total_ns: u128) -> Result<Value> {
    let g = u128::from(size);
    let serial = mul(g, total_ns)?;
    let urgent_work = mul(URGENT_SECONDS, BUDGET_NS)?;
    let weekly_work = mul(WEEKLY_SECONDS, BUDGET_NS)?;
    let groups_900 = mul(lanes, urgent_work / serial)?;
    let groups_week = mul(lanes, weekly_work / serial)?;
    let packs_900 = mul(groups_900, g)?;
    let packs_week = mul(groups_week, g)?;
    let need_900 = mul(q, URGENT_SECONDS)?;
    let need_week = mul(q, WEEKLY_SECONDS)?;
    Ok(json!({
        "first_completion_ns": to_u64(serial)?,
        "first_fit_900": serial <= URGENT_DEADLINE_NS,
        "groups_900": to_u64(groups_900)?,
        "packs_900": to_u64(packs_900)?,
        "required_900_packs": to_u64(need_900)?,
        "urgent_bound_fit": packs_900 >= need_900,
        "groups_week": to_u64(groups_week)?,
        "packs_week": to_u64(packs_week)?,
        "required_week_packs": to_u64(need_week)?,
        "weekly_bound_fit": packs_week >= need_week,
    }))
}

fn variant(
    row: &RowInfo,
    case: &CaseInfo,
    q: u128,
    window: Window,
    traffic: u128,
    dispersed_extra: u128,
) -> Result<Value> {
    require(q > 0, "zero overlap repair rate")?;
    let lanes = ceil_div(mul(q, window.total_ns)?, BUDGET_NS)?;
    let single_lane_fit = lanes <= 1;
    let max_cut = BUDGET_NS / q;
    let cut_fit = mul(q, window.cut_ns)? <= BUDGET_NS;
    let h = Headroom::new(row, case, lanes)?;
    let headroom_fit = h.fits();
    let traffic_fit = case.free.is_some_and(|room| traffic <= room);
    let resources_fit = case.d055 && traffic_fit && headroom_fit;
    let exclusion_fit = resources_fit && cut_fit;
    let grouped = grouped(
        row,
        case,
        q,
        case.free,
        traffic,
        resources_fit,
        dispersed_extra,
    )?;
    let deadline = deadline(q, lanes, case.size, window.total_ns)?;
    let schedule_fit = exclusion_fit
        && deadline["urgent_bound_fit"] == true
        && deadline["weekly_bound_fit"] == true;
    Ok(json!({
        "lanes": to_u64(lanes)?,
        "single_lane_fit": single_lane_fit,
        "cut_fit": cut_fit,
        "max_permitted_cut_ns": to_u64(max_cut)?,
        "headroom_watches": to_u64(h.watches)?,
        "headroom_instances": to_u64(h.instances)?,
        "headroom_files": to_u64(h.files)?,
        "headroom_queue": to_u64(h.queue)?,
        "headroom_memory": to_u64(h.memory)?,
        "headroom_limits_fit": h.limits_fit,
        "headroom_memory_fit": h.memory_fit,
        "headroom_fit": headroom_fit,
        "resources_fit": resources_fit,
        "private_staging_bytes": to_u64(h.stage)?,
        "exclusion_fit": exclusion_fit,
        "whole":if exclusion_fit{whole::price(row,case,q,window,lanes)?}else{Value::Null},
        "schedule_fit": schedule_fit,
        "joint_device": schedule_fit && case.clock,
        "single_owner_fit": schedule_fit && single_lane_fit,
        "grouped": grouped,
        "deadline": deadline,
    }))
}

fn rate_case(row: &RowInfo, case: &CaseInfo, q: u128, live: u128) -> Result<Value> {
    let (added, total) = traffic(q, live, row.guarded_keys)?;
    let free_after = case.free.and_then(|room| room.checked_sub(total));
    let traffic_fit = case.free.is_some_and(|room| total <= room);
    let dispersed_extra = group_extra(q, row.guarded_pack, case.g, 1)?;
    let early = variant(row, case, q, row.windows.early, total, dispersed_extra)?;
    let late = variant(row, case, q, row.windows.late, total, dispersed_extra)?;
    Ok(json!({
        "q": to_u64(q)?,
        "live_bps": to_u64(live)?,
        "added_bps": to_u64(added)?,
        "traffic_bps": to_u64(total)?,
        "traffic_fit": traffic_fit,
        "free_after_bps": opt_u64(free_after)?,
        "dispersed_extra_bps": to_u64(dispersed_extra)?,
        "modes": {"early": early, "late": late},
    }))
}

pub(in crate::order_check) fn compare(custody: &Value, samples: &[Sample]) -> Result<Value> {
    require(
        custody.get("schema").and_then(Value::as_str) == Some("qoredb-goals/verify-custody/v1")
            && custody.get("verified").and_then(Value::as_bool) == Some(true),
        "wrong or unverified custody receipt",
    )?;
    require(
        custody.get("qualification").and_then(Value::as_str) == Some("none"),
        "wrong custody qualification",
    )?;
    let capacity = object(custody, "capacity")?;
    require(
        capacity.get("frontier_sha256").and_then(Value::as_str) == Some(plan::PIN),
        "overlap frontier pin mismatch",
    )?;
    require(
        capacity.get("conditional").and_then(Value::as_bool) == Some(true),
        "unconditional custody receipt",
    )?;
    let device_ns = field(capacity, "device_ns")?;
    let limits_in = object(capacity, "limits")?;
    let limits = Limits {
        watches: u128::from(field(limits_in, "watches")?),
        instances: u128::from(field(limits_in, "instances")?),
        queue: u128::from(field(limits_in, "queue")?),
        files: u128::from(field(limits_in, "files")?),
    };
    let windows = max_windows(samples)?;
    let rows_in = array(capacity, "rows")?;
    require(rows_in.len() == 40, "overlap needs forty rows")?;
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(rows_in.len());
    for input in rows_in {
        let dense = flag(input, "dense")?;
        let pb = field(input, "pb")?;
        let n = field(input, "n")?;
        let k = field(input, "k")?;
        let volumes = field(input, "volumes")?;
        require(k == 3, "overlap requires three donors")?;
        require(
            plan::SIZES.contains(&u128::from(pb)) && SITE_COUNTS.contains(&n),
            "bad overlap placement",
        )?;
        require(seen.insert((dense, pb, n)), "duplicate overlap row")?;
        let pack = u128::from(field(input, "pack_bytes")?);
        let key = u128::from(field(input, "key_bytes")?);
        let guarded_pack = u128::from(field(input, "guarded_pack_bytes")?);
        let guarded_keys = u128::from(field(input, "guarded_keys_bytes")?);
        require(
            guarded_pack == plan::guarded(pack)? && guarded_keys == plan::guarded(key)?,
            "invalid overlap guarded sizes",
        )?;
        let resident = u128::from(field(input, "resident_budget")?);
        let low = u128::from(field(input, "low_repairs_per_s")?);
        let high = u128::from(field(input, "high_repairs_per_s")?);
        require(low <= high, "invalid overlap repair rates")?;
        let charges = object(input, "charges")?;
        let live_low = u128::from(field(charges, "live_low_bps")?);
        let live_high = u128::from(field(charges, "live_high_bps")?);
        let event = add(mul(4, sub(guarded_pack, pack)?)?, 2 * GUARD_PAGES)?;
        require(
            live_low == mul(low, event)? && live_high == mul(high, event)?,
            "custody rate and charge disagree",
        )?;
        let d = dense as usize;
        let row = RowInfo {
            dense,
            pb,
            n,
            k,
            volumes,
            pack,
            key,
            guarded_pack,
            guarded_keys,
            resident,
            low,
            high,
            live_low,
            live_high,
            windows: Windows {
                early: windows[d][1],
                late: windows[d][0],
            },
            limits,
        };
        let cases_in = array(input, "cases")?;
        require(cases_in.len() == GROUP_SIZES.len(), "overlap case count")?;
        let mut cases = Vec::with_capacity(GROUP_SIZES.len());
        for (case_in, &expected) in cases_in.iter().zip(&GROUP_SIZES) {
            let size = field(case_in, "size")?;
            require(size == expected, "overlap case order")?;
            let case = CaseInfo {
                size,
                g: u128::from(size),
                d055: flag(case_in, "d055_resources_fit")?,
                clock: flag(case_in, "clock_fit")?,
                free: optional(case_in, "free_bps")?.map(u128::from),
                watches: u128::from(field(case_in, "watches")?),
                instances: u128::from(field(case_in, "instances")?),
                files: u128::from(field(case_in, "files")?),
                memory: u128::from(field(case_in, "memory")?),
            };
            let low_rate = rate_case(&row, &case, row.low, row.live_low)?;
            let high_rate = rate_case(&row, &case, row.high, row.live_high)?;
            cases.push(json!({
                "size": size,
                "d055_resources_fit": case.d055,
                "free_bps": opt_u64(case.free)?,
                "clock_fit": case.clock,
                "rates": {"low": low_rate, "high": high_rate},
            }));
        }
        rows.push(json!({
            "dense": row.dense,
            "pb": row.pb,
            "n": row.n,
            "k": row.k,
            "volumes": row.volumes,
            "pack_bytes": to_u64(row.pack)?,
            "key_bytes": to_u64(row.key)?,
            "guarded_pack_bytes": to_u64(row.guarded_pack)?,
            "guarded_keys_bytes": to_u64(row.guarded_keys)?,
            "resident_budget": to_u64(row.resident)?,
            "low_repairs_per_s": to_u64(row.low)?,
            "high_repairs_per_s": to_u64(row.high)?,
            "modes": {
                "early": {"max_cut_ns": to_u64(row.windows.early.cut_ns)?, "max_total_ns": to_u64(row.windows.early.total_ns)?},
                "late": {"max_cut_ns": to_u64(row.windows.late.cut_ns)?, "max_total_ns": to_u64(row.windows.late.total_ns)?},
            },
            "cases": cases,
        }));
    }
    Ok(json!({
        "rows": rows,
        "device_ns": device_ns,
        "frontier_sha256": plan::PIN,
        "conditional": true,
        "limits": {
            "watches": to_u64(limits.watches)?,
            "instances": to_u64(limits.instances)?,
            "queue": to_u64(limits.queue)?,
            "files": to_u64(limits.files)?,
        },
        "assumptions": [
            "Conditional D057 overlap screen over the verified D056 unqualified receipt; original 40 unique rows x 12 sizes are priced in input order at low and high D056 repair rates and both early standby and late exclusion modes, using the maximum cut_ns and total_ns per profile and mode.",
            "Rate budget is 800000000 ns/s (20% reserve): lanes=ceil(q*max_total_ns/budget), single_lane_fit=lanes<=1, cut_fit=q*max_cut_ns<=budget and max permitted cut=floor(budget/q). cut_ns is drain through the first successful replacement-grant reads, not just unlock; total_ns includes retirement.",
            "For every passing exclusion screen, whole separately prices the least lanes completing enough whole groups by both deadlines, including scratch and headroom at the larger count. No lane staggering, queueing, skew or shared-device throughput is proven.",
            "Per-site headroom scales with lanes: watches+16*lanes, instances+2*lanes, files+6*lanes, queue capacity max(16, ceil(watches/instances)); memory=case.memory+n*lanes*32 MiB against resident_budget, using D056 host limits. Private staging on lost target is reported as lanes*size*(P+key_bytes+8192) bytes; no scratch limit or absolute throughput is claimed.",
            "Traffic keeps D056 live_{low,high}_bps, always adds ceil(9*q*(guarded_keys_bytes+8320)/5) for donor read/write/readback of three co-located book roles in five and 8320*q for two guarded selector pages, with no extra credit. D056 free_bps is nullable and only nonnegative room after all charges counts; resources_fit requires D055, traffic and headroom.",
            "Ideal grouped read for g=size already-due members m in [1,g] adds ceil(q*G*(g-m)/m) bytes/s with G=guarded_pack_bytes. min_members tests the traffic boundary, dispersed_fit tests m=1. schedule_fit intersects resources, cut, urgent and weekly screens for a whole group due. joint_device also requires the decision clock; single_owner_fit instead requires one staging lane.",
            "Deadline sensitivities are estimates, not deployment: one group serial in a lane costs size*max_total_ns with first completion compared with 900 s; whole groups under 900 s are lanes*floor(900e9*0.8/(size*max_total_ns)) with pack equivalents compared with q*900, and the same weekly bound uses 604800 s. Keep charged monitor memory; no absolute scratch or throughput claim.",
        ],
    }))
}

#[cfg(test)]
mod tests;
