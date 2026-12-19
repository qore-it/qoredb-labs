use super::super::super::plan;
use super::source::{Limits, Profile};
use super::*;
use crate::order_check::require;

#[derive(Clone, Copy)]
pub(super) struct ModelInput<'a> {
    pub profile: &'a Profile,
    pub p: u128,
    pub slots: u128,
    pub g: u128,
    pub q: u128,
    pub floor: u128,
    pub free: u128,
    pub guarded_pack: u128,
    pub retry_bytes: u128,
    pub split: bool,
}

pub(super) struct ScenarioResult {
    pub wait_ns: u128,
    pub workers: u128,
    pub total_ns: u128,
    pub cadence_ns: u128,
    pub r_900: u128,
    pub h_900: u128,
    pub m_900: Option<u128>,
    pub r_week: u128,
    pub h_week: u128,
    pub m_week: Option<u128>,
    pub min_useful: Option<u128>,
    pub extra_bps: Option<u128>,
    pub free_after_extra_bps: Option<u128>,
    pub fit: bool,
}

pub(super) struct Reserve {
    pub watches: u128,
    pub instances: u128,
    pub files: u128,
    pub memory: u128,
}

pub(super) struct Headroom {
    pub watches: u128,
    pub instances: u128,
    pub files: u128,
    pub queue: u128,
    pub memory: u128,
    pub limits_fit: bool,
    pub memory_fit: bool,
}

fn extra_bps(q: u128, guarded: u128, g: u128, m: u128) -> Result<u128> {
    super::super::pair::grouped::extra(q, guarded, g, m)
}

fn total_ns(profile: &Profile, wait: u128) -> Result<u128> {
    plan::add(
        plan::add(profile.prep_ns, profile.selector_ns)?,
        plan::add(profile.tail_ns, wait)?,
    )
}

fn cadence(input: &ModelInput<'_>, wait: u128, workers: u128) -> Result<u128> {
    require(
        input.p > 0 && input.slots > 1 && workers > 0 && input.g > 0 && input.q > 0,
        "zero admission model input",
    )?;
    let prep_sel_wait = plan::add(
        plan::add(input.profile.prep_ns, input.profile.selector_ns)?,
        wait,
    )?;
    let total = plan::add(prep_sel_wait, input.profile.tail_ns)?;
    let dispose = plan::add(input.profile.selector_ns, input.profile.tail_ns)?;
    let tail_by_workers = plan::ceil_div(input.profile.tail_ns, workers)?;
    let prep_lanes = plan::ceil_div(prep_sel_wait, input.p)?;
    let stage = if input.split {
        plan::ceil_div(dispose, SPLIT_CLAIMS - 1)?
    } else {
        plan::ceil_div(total, plan::sub(input.slots, 1)?)?
    };
    let mut cadence = plan::mul(2, input.profile.cut_ns)?;
    for term in [
        input.profile.selector_ns,
        tail_by_workers,
        prep_lanes,
        stage,
    ] {
        cadence = cadence.max(term);
    }
    Ok(cadence)
}

fn horizon(seconds: u128, total: u128, cadence: u128, p: u128, g: u128) -> Result<(u128, u128)> {
    require(cadence > 0 && p > 0 && g > 0, "zero admission horizon")?;
    let work = plan::mul(BUDGET_NS, seconds)?;
    if work < total {
        return Ok((0, 0));
    }
    let r = plan::add(1, plan::sub(work, total)? / cadence)?;
    let pg = plan::mul(p, g)?;
    let blocks = r / pg;
    let rem = r % pg;
    let threshold = plan::mul(p, plan::sub(g, 1)?)?;
    let extra = rem.saturating_sub(threshold);
    let h = plan::add(plan::mul(blocks, p)?, extra)?;
    Ok((r, h))
}

fn required_groups(q: u128, seconds: u128, m: u128) -> Result<u128> {
    require(m > 0, "zero admission useful members")?;
    plan::ceil_div(plan::mul(q, seconds)?, plan::mul(2, m)?)
}

pub(super) fn scenario(
    input: &ModelInput<'_>,
    wait: u128,
    workers: u128,
    resources_fit: bool,
) -> Result<ScenarioResult> {
    let total = total_ns(input.profile, wait)?;
    let cadence_ns = cadence(input, wait, workers)?;
    let (r_900, h_900) = horizon(URGENT_SECONDS, total, cadence_ns, input.p, input.g)?;
    let (r_week, h_week) = horizon(WEEKLY_SECONDS, total, cadence_ns, input.p, input.g)?;
    let m_900 = if h_900 > 0 {
        Some(plan::ceil_div(
            plan::mul(input.q, URGENT_SECONDS)?,
            plan::mul(2, h_900)?,
        )?)
    } else {
        None
    };
    let m_week = if h_week > 0 {
        Some(plan::ceil_div(
            plan::mul(input.q, WEEKLY_SECONDS)?,
            plan::mul(2, h_week)?,
        )?)
    } else {
        None
    };
    let (min_useful, extra, residual, fit) = match (m_900, m_week) {
        (Some(a), Some(b)) => {
            let m = a.max(b).max(input.floor);
            if m <= input.g {
                let extra = extra_bps(input.q, input.guarded_pack, input.g, m)?;
                let residual = input.free.checked_sub(extra);
                (
                    Some(m),
                    Some(extra),
                    residual,
                    resources_fit && residual.is_some(),
                )
            } else {
                (Some(m), None, None, false)
            }
        }
        _ => (None, None, None, false),
    };
    Ok(ScenarioResult {
        wait_ns: wait,
        workers,
        total_ns: total,
        cadence_ns,
        r_900,
        h_900,
        m_900,
        r_week,
        h_week,
        m_week,
        min_useful,
        extra_bps: extra,
        free_after_extra_bps: residual,
        fit,
    })
}

pub(super) fn fits_wait(
    input: &ModelInput<'_>,
    wait: u128,
    useful: u128,
    resources_fit: bool,
) -> Result<bool> {
    if !resources_fit || useful == 0 || useful < input.floor || useful > input.g {
        return Ok(false);
    }
    let total = total_ns(input.profile, wait)?;
    let cadence_ns = cadence(input, wait, BASELINE_WORKERS)?;
    let (_, h_900) = horizon(URGENT_SECONDS, total, cadence_ns, input.p, input.g)?;
    let (_, h_week) = horizon(WEEKLY_SECONDS, total, cadence_ns, input.p, input.g)?;
    if h_900 < required_groups(input.q, URGENT_SECONDS, useful)?
        || h_week < required_groups(input.q, WEEKLY_SECONDS, useful)?
    {
        return Ok(false);
    }
    let extra = extra_bps(input.q, input.guarded_pack, input.g, useful)?;
    Ok(extra <= input.free)
}

pub(super) fn max_wait(input: &ModelInput<'_>, useful: u128, resources_fit: bool) -> Result<u128> {
    require(
        resources_fit && fits_wait(input, 0, useful, resources_fit)?,
        "baseline wait predicate false",
    )?;
    let high = plan::mul(BUDGET_NS, URGENT_SECONDS)?;
    require(
        !fits_wait(input, high, useful, resources_fit)?,
        "baseline wait predicate unbounded",
    )?;
    let mut lo = 0u128;
    let mut hi = high;
    while plan::add(lo, 1)? < hi {
        let mid = lo + (hi - lo) / 2;
        if fits_wait(input, mid, useful, resources_fit)? {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    require(
        fits_wait(input, lo, useful, resources_fit)?
            && !fits_wait(input, plan::add(lo, 1)?, useful, resources_fit)?,
        "admission wait monotonicity",
    )?;
    Ok(lo)
}

pub(super) fn retry_pairs(
    input: &ModelInput<'_>,
    m: u128,
    h_900: u128,
    h_week: u128,
    residual: u128,
) -> Result<u128> {
    require(
        m > 0 && m <= input.g && input.retry_bytes > 0,
        "invalid admission retry input",
    )?;
    let one = |seconds: u128, h: u128| -> Result<u128> {
        let due = required_groups(input.q, seconds, m)?;
        let spare = plan::sub(h, due)?;
        let room =
            plan::mul(seconds, residual)? / plan::mul(plan::mul(2, input.g)?, input.retry_bytes)?;
        let whole = spare.min(room);
        Ok(plan::mul(whole, 1_000_000)? / due)
    };
    Ok(one(URGENT_SECONDS, h_900)?.min(one(WEEKLY_SECONDS, h_week)?))
}

pub(super) fn headroom(
    extra_claims: u128,
    site_count: u128,
    base: &Reserve,
    limits: &Limits,
    resident: u128,
) -> Result<Headroom> {
    require(
        base.instances > 0 && site_count > 0,
        "zero admission headroom base",
    )?;
    let watches = plan::add(base.watches, plan::mul(extra_claims, CLAIM_WATCHES)?)?;
    let instances = plan::add(base.instances, plan::mul(extra_claims, CLAIM_INSTANCES)?)?;
    let files = plan::add(base.files, plan::mul(extra_claims, CLAIM_FILES)?)?;
    let memory = plan::add(
        base.memory,
        plan::mul(plan::mul(extra_claims, CLAIM_MEMORY)?, site_count)?,
    )?;
    let queue = plan::ceil_div(watches, instances)?.max(MIN_QUEUE);
    let limits_fit = watches <= limits.watches
        && instances <= limits.instances
        && files <= limits.files
        && queue <= limits.queue;
    let memory_fit = memory <= resident;
    Ok(Headroom {
        watches,
        instances,
        files,
        queue,
        memory,
        limits_fit,
        memory_fit,
    })
}
