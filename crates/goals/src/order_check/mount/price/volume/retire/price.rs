use super::super::super::plan::{add, ceil_div, mul, sub};
use super::deadline::{self, Part};
use super::grouped;
use super::*;
use crate::order_check::require;
use serde_json::{Value, json};

const CLAIM_WATCHES: u128 = 32;
const CLAIM_INSTANCES: u128 = 4;
const CLAIM_FILES: u128 = 16;
const CLAIM_MEMORY: u128 = 256 * 1024;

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
    fn new(
        row: &RowInfo,
        case: &CaseInfo,
        lanes: u128,
        prior_lanes: u128,
        base: &PriorHeadroom,
    ) -> Result<Self> {
        let extra = sub(lanes, prior_lanes)?;
        let watches = add(
            add(base.watches, mul(LANE_WATCHES, extra)?)?,
            mul(2, CLAIM_WATCHES)?,
        )?;
        let instances = add(
            add(base.instances, mul(LANE_INSTANCES, extra)?)?,
            mul(2, CLAIM_INSTANCES)?,
        )?;
        let files = add(
            add(base.files, mul(LANE_FILES, extra)?)?,
            mul(2, CLAIM_FILES)?,
        )?;
        let queue = ceil_div(watches, instances)?.max(MIN_QUEUE);
        let n = u128::from(row.n);
        let lane_memory = mul(mul(extra, n)?, mul(2, LAYER_MEMORY)?)?;
        let claim_memory = mul(mul(2, n)?, CLAIM_MEMORY)?;
        let memory = add(add(base.memory, lane_memory)?, claim_memory)?;
        let limits_fit = watches <= row.limits.watches
            && instances <= row.limits.instances
            && files <= row.limits.files
            && queue <= row.limits.queue;
        let memory_fit = memory <= row.resident;
        let stage = mul(
            mul(mul(2, add(lanes, 2)?)?, case.g)?,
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

fn retry_cost(row: &RowInfo) -> Result<u128> {
    add(row.full_retry, add(mul(2, 4160)?, mul(3, 4160)?)?)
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
    capture: u128,
    retry: u128,
    conflict_add: u128,
) -> Result<Value> {
    let q = rate.q;
    require(q > 0, "zero retirement rate")?;
    let traffic = add(rate.traffic, capture)?;
    let traffic_fit = case.free.is_some_and(|room| traffic <= room);
    let free_after = case.free.and_then(|room| room.checked_sub(traffic));
    let inherited = rate.inherited;
    let cut_fit = mul(q, window.cut_ns)? <= BUDGET_NS;
    let selector_fit = mul(q, window.selector_ns)? <= 2 * BUDGET_NS;
    let min_workers = ceil_div(mul(q, window.cleanup_ns)?, 2 * BUDGET_NS)?;
    let min_credits = ceil_div(mul(q, window.occupied_ns)?, 2 * BUDGET_NS)?;
    let workers_fit = min_workers <= 2;
    let credit_fit = min_credits <= 2;
    let remaining_stall = if credit_fit {
        let used = mul(q, window.occupied_ns)?;
        Some(sub(4 * BUDGET_NS, used)? / q)
    } else {
        None
    };
    let prebooked_credits = ceil_div(mul(q, window.total_ns)?, 2 * BUDGET_NS)?;
    let single_preparer_pair = mul(q, window.foreground_ns)? <= 2 * BUDGET_NS;
    let productive = ceil_div(mul(q, window.foreground_ns)?, 2 * BUDGET_NS)?;
    let urgent = deadline::part(q, case.g, window.foreground_ns, URGENT_SECONDS)?;
    let weekly = deadline::part(q, case.g, window.foreground_ns, WEEKLY_SECONDS)?;
    let fresh = deadline::required(productive, &urgent, &weekly);
    let required = match (fresh, rate.prior_lanes) {
        (Some(a), Some(b)) => Some(a.max(b)),
        _ => None,
    };
    let urgent_fit = match required {
        Some(lanes) => deadline::fits(&urgent, lanes, q, URGENT_SECONDS, case.g)?,
        None => false,
    };
    let weekly_fit = match required {
        Some(lanes) => deadline::fits(&weekly, lanes, q, WEEKLY_SECONDS, case.g)?,
        None => false,
    };
    let deadlines_fit = urgent_fit && weekly_fit;
    let headroom = match (required, rate.prior_lanes, rate.headroom) {
        (Some(lanes), Some(prior), Some(base)) => {
            Some(Headroom::new(row, case, lanes, prior, &base)?)
        }
        _ => None,
    };
    let headroom_limits_fit = headroom.as_ref().is_some_and(|h| h.limits_fit);
    let headroom_memory_fit = headroom.as_ref().is_some_and(|h| h.memory_fit);
    let headroom_fit = headroom.as_ref().is_some_and(Headroom::fits);
    let resources_fit = inherited && traffic_fit && headroom_fit;
    let schedule_fit =
        resources_fit && deadlines_fit && cut_fit && selector_fit && workers_fit && credit_fit;
    let single_preparer_fit = schedule_fit && single_preparer_pair;
    let one_stalled_credit_fit = schedule_fit && min_credits <= 1;
    let prebooked_fit = schedule_fit && prebooked_credits <= 2;
    let joint_device = schedule_fit && case.clock;
    let grouped_json = grouped::evaluate(&grouped::Input {
        q,
        traffic,
        free: case.free.filter(|_| resources_fit),
        g: case.g,
        guarded: row.guarded_pack,
        lanes: required,
        urgent: &urgent,
        weekly: &weekly,
    })?;
    let max_retries = match free_after.filter(|_| schedule_fit) {
        Some(room) => Some(to_u64(mul(room, 1_000_000)? / mul(q, retry)?)?),
        None => None,
    };
    let conflict_traffic = add(traffic, conflict_add)?;
    let conflict_free = case
        .free
        .and_then(|room| room.checked_sub(conflict_traffic));
    let conflict_fit = schedule_fit && case.free.is_some_and(|room| conflict_traffic <= room);
    Ok(json!({
        "traffic_bps": to_u64(traffic)?,
        "traffic_fit": traffic_fit,
        "free_after_bps": opt_u64(free_after)?,
        "inherited_fit": inherited,
        "resources_fit": resources_fit,
        "cut_fit": cut_fit,
        "selector_fit": selector_fit,
        "min_workers": to_u64(min_workers)?,
        "min_credits": to_u64(min_credits)?,
        "workers_fit": workers_fit,
        "credit_fit": credit_fit,
        "remaining_stall_ns": opt_u64(remaining_stall)?,
        "prebooked_credits": to_u64(prebooked_credits)?,
        "prebooked_fit": prebooked_fit,
        "single_preparer_fit": single_preparer_fit,
        "one_stalled_credit_fit": one_stalled_credit_fit,
        "productive_pair_lanes": to_u64(productive)?,
        "required_lanes": opt_u64(required)?,
        "deadlines_fit": deadlines_fit,
        "headroom_watches": opt_u64(headroom.as_ref().map(|h| h.watches))?,
        "headroom_instances": opt_u64(headroom.as_ref().map(|h| h.instances))?,
        "headroom_files": opt_u64(headroom.as_ref().map(|h| h.files))?,
        "headroom_queue": opt_u64(headroom.as_ref().map(|h| h.queue))?,
        "headroom_memory": opt_u64(headroom.as_ref().map(|h| h.memory))?,
        "headroom_limits_fit": headroom_limits_fit,
        "headroom_memory_fit": headroom_memory_fit,
        "headroom_fit": headroom_fit,
        "private_staging_bytes": opt_u64(headroom.as_ref().map(|h| h.stage))?,
        "deadline": deadline_json(&urgent, &weekly, urgent_fit, weekly_fit)?,
        "grouped": grouped_json,
        "schedule_fit": schedule_fit,
        "max_retries_per_million_useful": max_retries,
        "one_in_two_conflict": {
            "traffic_bps": to_u64(conflict_traffic)?,
            "free_after_bps": opt_u64(conflict_free)?,
            "fit": conflict_fit,
        },
        "joint_device": joint_device,
    }))
}

pub(super) fn rate(row: &RowInfo, case: &CaseInfo, rate: &RateSpec) -> Result<Value> {
    let q = rate.q;
    require(q > 0, "zero retirement rate")?;
    let capture = mul(q, mul(2, 4160)?)?;
    let retry = retry_cost(row)?;
    let conflict_add = ceil_div(mul(q, retry)?, 2)?;
    let max_cut = BUDGET_NS / q;
    let max_selector = (2 * BUDGET_NS) / q;
    let max_occupied = (4 * BUDGET_NS) / q;
    let pairs_900 = ceil_div(mul(q, URGENT_SECONDS)?, mul(2, case.g)?)?;
    let pairs_week = ceil_div(mul(q, WEEKLY_SECONDS)?, mul(2, case.g)?)?;
    let inline = variant(
        row,
        case,
        rate,
        row.windows[0],
        capture,
        retry,
        conflict_add,
    )?;
    let queued = variant(
        row,
        case,
        rate,
        row.windows[1],
        capture,
        retry,
        conflict_add,
    )?;
    Ok(json!({
        "q": to_u64(q)?,
        "inherited_traffic_bps": to_u64(rate.traffic)?,
        "selector_saving_bps": to_u64(rate.selector_saving)?,
        "capture_extra_bps": to_u64(capture)?,
        "conflict_retry_bytes": to_u64(retry)?,
        "conflict_extra_bps": to_u64(conflict_add)?,
        "max_permitted_cut_ns": to_u64(max_cut)?,
        "max_permitted_selector_ns": to_u64(max_selector)?,
        "max_permitted_occupied_ns": to_u64(max_occupied)?,
        "pairs_needed_900": to_u64(pairs_900)?,
        "pairs_needed_week": to_u64(pairs_week)?,
        "inherited_required_lanes": opt_u64(rate.prior_lanes)?,
        "inherited_strict_peak": rate.inherited,
        "modes": {"inline": inline, "queued": queued},
    }))
}
