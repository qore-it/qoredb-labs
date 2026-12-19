use super::super::super::plan::{add, ceil_div, mul, sub};
use super::deadline;
use super::*;
use crate::order_check::{bad, require};
use serde_json::Value;

pub(super) type BaseReserve = (u128, u128, u128, u128);

fn uint(value: &Value, key: &str) -> Result<u64> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("missing unsigned pair field"))
}

pub(super) fn field(value: &Value, key: &str) -> Result<u64> {
    let n = uint(value, key)?;
    require(n > 0, "zero pair field")?;
    Ok(n)
}

pub(super) fn optional(value: &Value, key: &str) -> Result<Option<u64>> {
    match value.get(key) {
        Some(x) if x.is_null() => Ok(None),
        Some(x) => x
            .as_u64()
            .map(Some)
            .ok_or_else(|| bad("expected unsigned pair field")),
        None => Err(bad("missing pair field")),
    }
}

fn optional_pos(value: &Value, key: &str) -> Result<Option<u128>> {
    match optional(value, key)? {
        Some(0) => Err(bad("zero pair field")),
        Some(n) => Ok(Some(u128::from(n))),
        None => Ok(None),
    }
}

fn optional_lanes(value: &Value, key: &str) -> Result<Option<u128>> {
    match optional(value, key)? {
        Some(0) => Err(bad("zero pair lane count")),
        Some(n) => Ok(Some(u128::from(n))),
        None => Ok(None),
    }
}

pub(super) fn flag(value: &Value, key: &str) -> Result<bool> {
    value
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing pair boolean"))
}

pub(super) fn object<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value
        .get(key)
        .filter(|x| x.is_object())
        .ok_or_else(|| bad("missing pair object"))
}

pub(super) fn array<'a>(value: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing pair array"))
}

#[derive(Clone, Copy)]
pub(super) struct D058Window {
    pub cut: u128,
    pub peak: u128,
    pub total: u128,
}

pub(super) fn d058_window(value: &Value) -> Result<D058Window> {
    let cut = u128::from(field(value, "max_cut_ns")?);
    let peak = u128::from(field(value, "max_peak_cut_ns")?);
    let delivery = u128::from(field(value, "max_delivery_ns")?);
    let selector = u128::from(field(value, "max_selector_ns")?);
    let total = u128::from(field(value, "max_total_ns")?);
    let retire = u128::from(field(value, "max_retire_ns")?);
    require(
        peak <= cut
            && cut <= delivery
            && delivery <= selector
            && selector <= total
            && retire <= selector,
        "bad D058 sample window",
    )?;
    Ok(D058Window { cut, peak, total })
}

pub(super) struct RowDraft {
    pub n: u64,
    pub pack: u128,
    pub key: u128,
    pub guarded_pack: u128,
    pub guarded_keys: u128,
    pub volumes: u64,
    pub resident: u128,
    pub full_retry: u128,
    pub limits: Limits,
    pub shared: D058Window,
}

pub(super) fn parse_rate(
    rate: &Value,
    expected_q: u64,
    free: Option<u128>,
    d055: bool,
    g: u128,
    row: &RowDraft,
) -> Result<(RateSpec, Option<BaseReserve>)> {
    let q = u128::from(field(rate, "q")?);
    require(q == u128::from(expected_q), "D058 rate q mismatch")?;
    let inherited = u128::from(field(rate, "inherited_traffic_bps")?);
    let event = add(
        mul(4, sub(row.guarded_pack, row.pack)?)?,
        mul(2, GUARD_PAGES)?,
    )?;
    let live = mul(q, event)?;
    let book = add(row.guarded_keys, GUARD_PAGES)?;
    let donor = ceil_div(mul(mul(9, q)?, book)?, 5)?;
    let added = add(donor, mul(GUARD_PAGES, q)?)?;
    require(inherited == add(live, added)?, "D058 traffic mismatch")?;
    let saving = u128::from(field(rate, "selector_saving_bps")?);
    require(
        saving == mul(mul(q, 3)?, 4160)? / 2,
        "D058 selector saving mismatch",
    )?;
    require(
        u128::from(field(rate, "max_permitted_cut_ns")?) == (2 * BUDGET_NS) / q,
        "D058 cut screen mismatch",
    )?;
    require(
        u128::from(field(rate, "max_permitted_peak_cut_ns")?) == BUDGET_NS / q,
        "D058 peak screen mismatch",
    )?;
    let two_g = mul(2, g)?;
    require(
        u128::from(field(rate, "pairs_needed_900")?) == ceil_div(mul(q, URGENT_SECONDS)?, two_g)?,
        "D058 900 s pairs mismatch",
    )?;
    require(
        u128::from(field(rate, "pairs_needed_week")?) == ceil_div(mul(q, WEEKLY_SECONDS)?, two_g)?,
        "D058 week pairs mismatch",
    )?;
    let conflict_extra = ceil_div(mul(q, row.full_retry)?, 2)?;
    require(
        u128::from(field(rate, "conflict_extra_bps")?) == conflict_extra,
        "D058 conflict extra mismatch",
    )?;
    let modes = object(rate, "modes")?;
    let _ = object(modes, "serial")?;
    let shared = object(modes, "shared")?;
    let traffic = u128::from(field(shared, "traffic_bps")?);
    require(
        traffic == sub(inherited, saving)?,
        "D058 shared traffic mismatch",
    )?;
    let traffic_fit = flag(shared, "traffic_fit")?;
    require(
        traffic_fit == free.is_some_and(|room| traffic <= room),
        "D058 traffic fit mismatch",
    )?;
    let free_after = optional(shared, "free_after_bps")?.map(u128::from);
    require(
        free_after == free.and_then(|room| room.checked_sub(traffic)),
        "D058 free after mismatch",
    )?;
    let productive = u128::from(field(shared, "productive_pair_lanes")?);
    require(
        productive == ceil_div(mul(q, row.shared.total)?, 2 * BUDGET_NS)?,
        "D058 productive lanes mismatch",
    )?;
    let urgent = deadline::part(q, g, row.shared.total, URGENT_SECONDS)?;
    let weekly = deadline::part(q, g, row.shared.total, WEEKLY_SECONDS)?;
    let required = deadline::required(productive, &urgent, &weekly);
    let deadline_in = object(shared, "deadline")?;
    require(
        u128::from(uint(deadline_in, "pairs_per_lane_900")?) == urgent.pairs_per_lane,
        "D058 900 s cycle mismatch",
    )?;
    require(
        optional_lanes(deadline_in, "lanes_900")? == urgent.lanes,
        "D058 900 s lanes mismatch",
    )?;
    require(
        u128::from(uint(deadline_in, "pairs_per_lane_week")?) == weekly.pairs_per_lane,
        "D058 week cycle mismatch",
    )?;
    require(
        optional_lanes(deadline_in, "lanes_week")? == weekly.lanes,
        "D058 week lanes mismatch",
    )?;
    let prior_lanes = optional_lanes(shared, "required_lanes")?;
    require(prior_lanes == required, "D058 required lanes mismatch")?;
    let urgent_fit = match required {
        Some(lanes) => deadline::fits(&urgent, lanes, q, URGENT_SECONDS, g)?,
        None => false,
    };
    require(
        flag(deadline_in, "fit_900")? == urgent_fit,
        "D058 900 s fit mismatch",
    )?;
    let weekly_fit = match required {
        Some(lanes) => deadline::fits(&weekly, lanes, q, WEEKLY_SECONDS, g)?,
        None => false,
    };
    require(
        flag(deadline_in, "fit_week")? == weekly_fit,
        "D058 week fit mismatch",
    )?;
    let cut_fit = flag(shared, "cut_fit")?;
    require(
        cut_fit == (mul(q, row.shared.cut)? <= 2 * BUDGET_NS),
        "D058 cut fit mismatch",
    )?;
    let peak_fit = flag(shared, "peak_cut_fit")?;
    require(
        peak_fit == (row.shared.peak <= BUDGET_NS / q),
        "D058 peak fit mismatch",
    )?;
    let hw = optional_pos(shared, "headroom_watches")?;
    let hi = optional_pos(shared, "headroom_instances")?;
    let hf = optional_pos(shared, "headroom_files")?;
    let hq = optional_pos(shared, "headroom_queue")?;
    let hm = optional_pos(shared, "headroom_memory")?;
    let stage = optional_pos(shared, "private_staging_bytes")?;
    let (headroom_fit, headroom, base) = match (required, hw, hi, hf, hq, hm) {
        (Some(lanes), Some(w), Some(i), Some(f), Some(qlen), Some(m)) => {
            require(
                qlen == ceil_div(w, i)?.max(MIN_QUEUE),
                "D058 headroom queue mismatch",
            )?;
            let limits_fit = w <= row.limits.watches
                && i <= row.limits.instances
                && f <= row.limits.files
                && qlen <= row.limits.queue;
            require(
                flag(shared, "headroom_limits_fit")? == limits_fit,
                "D058 headroom limits mismatch",
            )?;
            let memory_fit = m <= row.resident;
            require(
                flag(shared, "headroom_memory_fit")? == memory_fit,
                "D058 headroom memory mismatch",
            )?;
            let fit = limits_fit && memory_fit;
            require(
                flag(shared, "headroom_fit")? == fit,
                "D058 headroom fit mismatch",
            )?;
            let expected_stage = mul(
                mul(mul(2, lanes)?, g)?,
                add(add(row.pack, row.key)?, STAGE_EXTRA)?,
            )?;
            require(stage == Some(expected_stage), "D058 scratch mismatch")?;
            let base_w = sub(w, mul(LANE_WATCHES, lanes)?)?;
            let base_i = sub(i, mul(LANE_INSTANCES, lanes)?)?;
            let base_f = sub(f, mul(LANE_FILES, lanes)?)?;
            let memory_lanes = mul(u128::from(row.n), mul(2 * LAYER_MEMORY, lanes)?)?;
            let live_tokens = mul(32, u128::from(row.volumes))?;
            let base_m = sub(sub(m, memory_lanes)?, live_tokens)?;
            require(
                base_w > 0 && base_i > 0 && base_f > 0 && base_m > 0,
                "empty D058 base reserve",
            )?;
            (
                fit,
                Some(PriorHeadroom {
                    watches: w,
                    instances: i,
                    files: f,
                    memory: m,
                }),
                Some((base_w, base_i, base_f, base_m)),
            )
        }
        (None, None, None, None, None, None) => {
            require(
                !flag(shared, "headroom_limits_fit")?
                    && !flag(shared, "headroom_memory_fit")?
                    && !flag(shared, "headroom_fit")?
                    && stage.is_none(),
                "D058 empty headroom mismatch",
            )?;
            (false, None, None)
        }
        _ => return Err(bad("D058 headroom presence mismatch")),
    };
    let resources_fit = d055 && traffic_fit && headroom_fit;
    require(
        flag(shared, "resources_fit")? == resources_fit,
        "D058 resources fit mismatch",
    )?;
    let schedule_fit = resources_fit && cut_fit && urgent_fit && weekly_fit;
    require(
        flag(shared, "schedule_fit")? == schedule_fit,
        "D058 schedule fit mismatch",
    )?;
    let strict = schedule_fit && peak_fit;
    require(
        flag(shared, "strict_peak_intersection")? == strict,
        "D058 strict peak mismatch",
    )?;
    Ok((
        RateSpec {
            q,
            traffic,
            selector_saving: saving,
            prior_lanes: required,
            inherited: strict,
            headroom,
        },
        base,
    ))
}
