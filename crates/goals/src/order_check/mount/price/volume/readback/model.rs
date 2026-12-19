use super::super::super::plan;
use super::super::pair::grouped;
use super::source::{
    BUDGET_NS, Core, Row, URGENT_SECONDS, WEEKLY_SECONDS, Window, opt_u64, to_u64,
};
use crate::order_check::{Result, require};
use serde_json::{Value, json};

struct Evaluated {
    h900: u128,
    hweek: u128,
    m900: Option<u128>,
    mweek: Option<u128>,
    threshold: Option<u128>,
    m: Option<u128>,
    extra: Option<u128>,
    residual: Option<u128>,
    retries: Option<u128>,
}

pub(super) fn marker_bps(q: u128) -> Result<u128> {
    plan::ceil_div(plan::mul(plan::mul(q, 3)?, 4160)?, 2)
}

fn live_capacity(arm: usize, p: u128) -> Result<u128> {
    let slots = plan::sub(plan::add(p, 4)?, 1)?;
    let capacity = if arm == 2 { slots } else { slots / 2 };
    require(capacity > 0, "empty readback live capacity")?;
    Ok(capacity)
}

fn step_ns(window: &Window, capacity: u128) -> Result<u128> {
    let cleanup = plan::ceil_div(window.cleanup_ns, 2)?;
    let residence = plan::ceil_div(window.packed_ns, capacity)?;
    Ok(window
        .selector_ns
        .max(window.cut_ns)
        .max(plan::mul(2, window.peak_ns)?)
        .max(cleanup)
        .max(residence))
}

fn horizon_m(q: u128, seconds: u128, h: u128) -> Result<Option<u128>> {
    if h == 0 {
        return Ok(None);
    }
    Ok(Some(plan::ceil_div(
        plan::mul(q, seconds)?,
        plan::mul(2, h)?,
    )?))
}

fn threshold_members(
    q: u128,
    guarded: u128,
    g: u128,
    free: u128,
    marker: u128,
) -> Result<Option<u128>> {
    let available = match free.checked_sub(marker) {
        Some(x) => x,
        None => return Ok(None),
    };
    let base = plan::mul(q, guarded)?;
    let numerator = plan::mul(base, g)?;
    let denominator = plan::add(base, available)?;
    Ok(Some(plan::ceil_div(numerator, denominator)?))
}

fn evaluate_scale(
    row: &Row,
    core: &Core,
    marker: u128,
    h900: u128,
    hweek: u128,
) -> Result<Evaluated> {
    let (q, g) = (u128::from(row.q), u128::from(row.g));
    let threshold = threshold_members(q, row.guarded, g, core.free, marker)?;
    let m900 = horizon_m(q, URGENT_SECONDS, h900)?;
    let mweek = horizon_m(q, WEEKLY_SECONDS, hweek)?;
    let m = match (m900, mweek, threshold) {
        (Some(a), Some(b), Some(t)) => Some(a.max(b).max(core.floor).max(t)),
        _ => None,
    };
    let (extra, residual, retries) = match m {
        Some(x) if x <= g => {
            let e = grouped::extra(q, row.guarded, g, x)?;
            let r = core.free.checked_sub(marker).and_then(|a| a.checked_sub(e));
            let rt = match r {
                Some(v) => Some(plan::mul(v, 1_000_000)? / plan::mul(q, row.retry)?),
                None => None,
            };
            (Some(e), r, rt)
        }
        _ => (None, None, None),
    };
    Ok(Evaluated {
        h900,
        hweek,
        m900,
        mweek,
        threshold,
        m,
        extra,
        residual,
        retries,
    })
}

fn verdict(
    row: &Row,
    eval: Option<&Evaluated>,
    flags: (bool, bool, bool),
    inherited: bool,
) -> Result<Value> {
    let (first, selector, cut) = flags;
    let fit = inherited && selector && cut && eval.is_some_and(|e| e.residual.is_some());
    Ok(json!({
        "H_900":opt_u64(eval.map(|e|e.h900))?,"H_week":opt_u64(eval.map(|e|e.hweek))?,
        "m_900":opt_u64(eval.and_then(|e|e.m900))?,"m_week":opt_u64(eval.and_then(|e|e.mweek))?,
        "traffic_threshold":opt_u64(eval.and_then(|e|e.threshold))?,"min_useful":opt_u64(eval.and_then(|e|e.m))?,
        "extra_bps":opt_u64(eval.and_then(|e|e.extra))?,"residual_bps":opt_u64(eval.and_then(|e|e.residual))?,
        "max_full_role_retries_per_million_useful":opt_u64(eval.filter(|_|fit).and_then(|e|e.retries))?,
        "first_response_fit":first,"selector_fit":selector,"cut_fit":cut,
        "fit":fit,"optimistic_fit":fit,"joint_device":fit && row.clock,
    }))
}

pub(super) fn arm_value(
    row: &Row,
    core: Option<&Core>,
    window: &Window,
    arm: usize,
    marker: u128,
    flags: (bool, bool, bool),
    inherited: bool,
) -> Result<Value> {
    let (q, g) = (u128::from(row.q), u128::from(row.g));
    let live = match core {
        Some(core) => Some(live_capacity(arm, core.p)?),
        None => None,
    };
    let mut eval = None;
    let mut step = None;
    if let (Some(core), Some(capacity)) = (core, live) {
        let st = step_ns(window, capacity)?;
        let per_group = plan::mul(st, g)?;
        let h900 = core
            .h900
            .min(plan::mul(BUDGET_NS, URGENT_SECONDS)? / per_group);
        let hweek = core
            .hweek
            .min(plan::mul(BUDGET_NS, WEEKLY_SECONDS)? / per_group);
        eval = Some(evaluate_scale(row, core, marker, h900, hweek)?);
        step = Some(st);
    }
    let mut out = verdict(row, eval.as_ref(), flags, inherited)?;
    out["marker_bps"] = json!(to_u64(marker)?);
    out["live_pair_capacity"] = json!(opt_u64(live)?);
    out["step_ns"] = json!(opt_u64(step)?);
    out["single_preparer_fit"] =
        json!(out["fit"] == true && plan::mul(window.reservation_ns, q)? <= 2 * BUDGET_NS);
    Ok(out)
}

fn barrier_one(
    row: &Row,
    core: Option<&Core>,
    flags: (bool, bool, bool),
    inherited: bool,
    cycle: Option<u128>,
) -> Result<Value> {
    let g = u128::from(row.g);
    let mut eval = None;
    if let (Some(core), Some(cy)) = (core, cycle) {
        let per_group = plan::mul(cy, g)?;
        let waves900 = plan::mul(BUDGET_NS, URGENT_SECONDS)? / per_group;
        let waves_week = plan::mul(BUDGET_NS, WEEKLY_SECONDS)? / per_group;
        let h900 = core.h900.min(plan::mul(core.p, waves900)?);
        let hweek = core.hweek.min(plan::mul(core.p, waves_week)?);
        eval = Some(evaluate_scale(row, core, 0, h900, hweek)?);
    }
    let mut out = verdict(row, eval.as_ref(), flags, inherited)?;
    out["cycle_ns"] = json!(opt_u64(cycle)?);
    Ok(out)
}

pub(super) fn barrier_value(
    row: &Row,
    core: Option<&Core>,
    window: &Window,
    flags: (bool, bool, bool),
    inherited: bool,
) -> Result<Value> {
    let implementable_cycle = match core {
        Some(core) => Some(plan::add(
            row.prep_ns,
            plan::mul(core.p, window.settle_ns)?,
        )?),
        None => None,
    };
    let ideal_cycle = Some(plan::add(row.prep_ns, window.selector_ns)?);
    let spacing = window
        .selector_ns
        .max(plan::mul(2, window.peak_ns)?)
        .max(plan::ceil_div(window.cleanup_ns, 2)?);
    let pipelined = match core {
        Some(c) => Some(plan::add(
            plan::add(row.prep_ns, window.settle_ns)?,
            plan::mul(plan::sub(c.p, 1)?, spacing)?,
        )?),
        None => None,
    };
    Ok(json!({
        "serial_drain": barrier_one(row, core, flags, inherited, implementable_cycle)?,
        "pipelined_drain":barrier_one(row,core,flags,inherited,pipelined)?,
        "ideal_hypothetical": barrier_one(row, core, flags, inherited, ideal_cycle)?,
    }))
}
