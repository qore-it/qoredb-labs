use super::super::super::plan::{add, ceil_div, mul, sub};
use super::deadline::{self, Part};
use super::grouped;
use super::*;
use crate::order_check::require;
use serde_json::{Value, json};

pub(super) fn selector_saving(q: u128) -> Result<u128> {
    require(q > 0, "zero selector saving rate")?;
    Ok(mul(mul(q, 3)?, 4160)? / 2)
}

pub(super) fn conflict_extra(q: u128, full_retry: u128) -> Result<u128> {
    ceil_div(mul(q, full_retry)?, 2)
}

struct Headroom {
    watches: u128,
    instances: u128,
    files: u128,
    queue: u128,
    memory: u128,
    limits_fit: bool,
    memory_fit: bool,
    stage: u128,
}

impl Headroom {
    fn new(row: &RowInfo, case: &CaseInfo, base: &BaseReserve, lanes: u128) -> Result<Self> {
        let watches = add(base.watches, mul(2 * WATCHES_PER_LAYER, lanes)?)?;
        let instances = add(base.instances, mul(2 * INSTANCES_PER_LAYER, lanes)?)?;
        let files = add(base.files, mul(2 * FILES_PER_LAYER, lanes)?)?;
        let queue = ceil_div(watches, instances)?.max(MIN_QUEUE);
        let memory_lanes = mul(u128::from(row.n), mul(2 * LAYER_MEMORY, lanes)?)?;
        let live_tokens = mul(32, u128::from(row.volumes))?;
        let memory = add(add(base.memory, memory_lanes)?, live_tokens)?;
        let limits_fit = watches <= row.limits.watches
            && instances <= row.limits.instances
            && files <= row.limits.files
            && queue <= row.limits.queue;
        let memory_fit = memory <= row.resident;
        let stage = mul(
            mul(mul(2, lanes)?, case.g)?,
            add(add(row.pack, row.key)?, STAGE_EXTRA)?,
        )?;
        Ok(Self {
            watches,
            instances,
            files,
            queue,
            memory,
            limits_fit,
            memory_fit,
            stage,
        })
    }

    fn fits(&self) -> bool {
        self.limits_fit && self.memory_fit
    }
}

fn deadline_json(
    urgent: &Part,
    weekly: &Part,
    urgent_fit: bool,
    weekly_fit: bool,
) -> Result<Value> {
    Ok(json!({
        "pairs_per_lane_900": to_u64(urgent.pairs_per_lane)?,
        "lanes_900": opt_u64(urgent.lanes)?,
        "fit_900": urgent_fit,
        "pairs_per_lane_week": to_u64(weekly.pairs_per_lane)?,
        "lanes_week": opt_u64(weekly.lanes)?,
        "fit_week": weekly_fit,
    }))
}

fn variant(
    row: &RowInfo,
    case: &CaseInfo,
    rate: &RateSpec,
    window: Window,
    shared: bool,
    saving: u128,
) -> Result<Value> {
    let q = rate.q;
    let traffic = if shared {
        sub(rate.traffic_prior, saving)?
    } else {
        rate.traffic_prior
    };
    let traffic_fit = case.free.is_some_and(|room| traffic <= room);
    let free_after = case.free.and_then(|room| room.checked_sub(traffic));
    let productive = ceil_div(mul(q, window.total_ns)?, 2 * BUDGET_NS)?;
    let urgent = deadline::part(q, case.g, window.total_ns, URGENT_SECONDS)?;
    let weekly = deadline::part(q, case.g, window.total_ns, WEEKLY_SECONDS)?;
    let required = deadline::required(productive, &urgent, &weekly)?;
    let urgent_fit = match required {
        Some(lanes) => deadline::fits(&urgent, lanes, q, URGENT_SECONDS, case.g)?,
        None => false,
    };
    let weekly_fit = match required {
        Some(lanes) => deadline::fits(&weekly, lanes, q, WEEKLY_SECONDS, case.g)?,
        None => false,
    };
    let cut_fit = mul(q, window.cut_ns)? <= 2 * BUDGET_NS;
    let peak_limit = BUDGET_NS / q;
    let peak_fit = window.peak_cut_ns <= peak_limit;
    let headroom = match required {
        Some(lanes) => Some(Headroom::new(row, case, &rate.base, lanes)?),
        None => None,
    };
    let headroom_fit = headroom.as_ref().is_some_and(Headroom::fits);
    let limits_fit = headroom.as_ref().is_some_and(|h| h.limits_fit);
    let memory_fit = headroom.as_ref().is_some_and(|h| h.memory_fit);
    let watches = opt_u64(headroom.as_ref().map(|h| h.watches))?;
    let instances = opt_u64(headroom.as_ref().map(|h| h.instances))?;
    let files = opt_u64(headroom.as_ref().map(|h| h.files))?;
    let queue = opt_u64(headroom.as_ref().map(|h| h.queue))?;
    let memory = opt_u64(headroom.as_ref().map(|h| h.memory))?;
    let stage = opt_u64(headroom.as_ref().map(|h| h.stage))?;
    let resources_fit = case.inherited && traffic_fit && headroom_fit;
    let schedule_fit = resources_fit && cut_fit && urgent_fit && weekly_fit;
    let strict_peak_intersection = schedule_fit && peak_fit;
    let selector_fit = strict_peak_intersection && mul(q, window.selector_ns)? <= 2 * BUDGET_NS;
    let detached_fit = strict_peak_intersection && mul(q, window.delivery_ns)? <= 2 * BUDGET_NS;
    let retire_lanes = ceil_div(mul(q, window.retire_ns)?, 2 * BUDGET_NS)?;
    let single_pair_lane_fit = selector_fit && required == Some(1);
    let joint_device = selector_fit && case.clock;
    let grouped_json = grouped::evaluate(&grouped::Input {
        q,
        traffic,
        free: case.free.filter(|_| strict_peak_intersection),
        g: case.g,
        guarded: row.guarded_pack,
        lanes: required,
        urgent: &urgent,
        weekly: &weekly,
    })?;
    // A failed member breaks a ready pair and forfeits its shared marker saving.
    let retry = add(row.full_retry, if shared { 3 * 4160 } else { 0 })?;
    let max_retries = match free_after.filter(|_| strict_peak_intersection) {
        Some(room) => Some(to_u64(mul(room, 1_000_000)? / mul(q, retry)?)?),
        None => None,
    };
    let conflict_add = conflict_extra(q, row.full_retry)?;
    let conflict_traffic = add(rate.traffic_prior, conflict_add)?;
    let conflict_fit =
        strict_peak_intersection && case.free.is_some_and(|room| conflict_traffic <= room);
    let conflict_free = case
        .free
        .and_then(|room| room.checked_sub(conflict_traffic));
    Ok(json!({
        "traffic_bps": to_u64(traffic)?,
        "traffic_fit": traffic_fit,
        "free_after_bps": opt_u64(free_after)?,
        "productive_pair_lanes": to_u64(productive)?,
        "required_lanes": opt_u64(required)?,
        "single_pair_lane_fit": single_pair_lane_fit,
        "cut_fit": cut_fit,
        "peak_cut_fit": peak_fit,
        "strict_peak_intersection": strict_peak_intersection,
        "selector_fit":selector_fit,"detached_fit":detached_fit,"retire_lanes":to_u64(retire_lanes)?,
        "headroom_watches": watches,
        "headroom_instances": instances,
        "headroom_files": files,
        "headroom_queue": queue,
        "headroom_memory": memory,
        "headroom_limits_fit": limits_fit,
        "headroom_memory_fit": memory_fit,
        "headroom_fit": headroom_fit,
        "private_staging_bytes": stage,
        "resources_fit": resources_fit,
        "schedule_fit": schedule_fit,
        "joint_device": joint_device,
        "deadline": deadline_json(&urgent, &weekly, urgent_fit, weekly_fit)?,
        "grouped": grouped_json,
        "max_retries_per_million_useful": max_retries,
        "one_in_two_conflict": {
            "traffic_bps": to_u64(conflict_traffic)?,
            "free_after_bps": opt_u64(conflict_free)?,
            "fit": conflict_fit,
        },
    }))
}

pub(super) fn rate(row: &RowInfo, case: &CaseInfo, rate: &RateSpec) -> Result<Value> {
    let q = rate.q;
    let saving = selector_saving(q)?;
    let max_cut = (2 * BUDGET_NS) / q;
    let max_peak = BUDGET_NS / q;
    let pairs_900 = ceil_div(mul(q, URGENT_SECONDS)?, mul(2, case.g)?)?;
    let pairs_week = ceil_div(mul(q, WEEKLY_SECONDS)?, mul(2, case.g)?)?;
    let conflict_add = conflict_extra(q, row.full_retry)?;
    let shared = variant(row, case, rate, row.windows.shared, true, saving)?;
    let serial = variant(row, case, rate, row.windows.serial, false, saving)?;
    Ok(json!({
        "q": to_u64(q)?,
        "inherited_traffic_bps": to_u64(rate.traffic_prior)?,
        "selector_saving_bps": to_u64(saving)?,
        "max_permitted_cut_ns": to_u64(max_cut)?,
        "max_permitted_peak_cut_ns": to_u64(max_peak)?,
        "pairs_needed_900": to_u64(pairs_900)?,
        "pairs_needed_week": to_u64(pairs_week)?,
        "conflict_extra_bps": to_u64(conflict_add)?,
        "modes": {"shared": shared, "serial": serial},
    }))
}
