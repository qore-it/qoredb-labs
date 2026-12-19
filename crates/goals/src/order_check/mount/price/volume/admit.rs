//! D060 admission pricing over the internally verified D059 retirement receipt.
use super::super::plan;
use crate::order_check::Result;
use serde_json::{Value, json};

#[cfg(test)]
mod fixture;
mod model;
mod source;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_edges;

pub(super) const BUDGET_NS: u128 = 800_000_000;
pub(super) const URGENT_SECONDS: u128 = 900;
pub(super) const WEEKLY_SECONDS: u128 = 604_800;
pub(super) const SPLIT_CLAIMS: u128 = 4;
pub(super) const STAGE_EXTRA: u128 = 8192;
pub(super) const CLAIM_WATCHES: u128 = 32;
pub(super) const CLAIM_INSTANCES: u128 = 4;
pub(super) const CLAIM_FILES: u128 = 16;
pub(super) const CLAIM_MEMORY: u128 = 256 * 1024;
pub(super) const MIN_QUEUE: u128 = 16;
pub(super) const WAIT_1MS: u128 = 1_000_000;
pub(super) const WAIT_5MS: u128 = 5_000_000;
pub(super) const GROUP_SIZES: [u64; 12] = [1, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192];
pub(super) const SITE_COUNTS: [u64; 10] = [6, 8, 12, 16, 24, 32, 48, 64, 96, 128];
pub(super) const BASELINE_WORKERS: u128 = 2;
pub(super) const ONE_WORKER: u128 = 1;

pub(super) fn to_u64(value: u128) -> Result<u64> {
    u64::try_from(value)
        .map_err(|_| crate::order_check::bad("admission result exceeds JSON integer range"))
}

fn opt_u64(value: Option<u128>) -> Result<Option<u64>> {
    value.map(to_u64).transpose()
}

struct Credit {
    max_wait_m: u128,
    max_wait_full: u128,
    retry: u128,
}

fn scenario_value(
    result: Option<&model::ScenarioResult>,
    wait: u128,
    workers: u128,
) -> Result<Value> {
    match result {
        Some(s) => Ok(json!({
            "wait_ns": to_u64(s.wait_ns)?,
            "workers": to_u64(s.workers)?,
            "total_ns": to_u64(s.total_ns)?,
            "cadence_ns": to_u64(s.cadence_ns)?,
            "R_900": to_u64(s.r_900)?,
            "H_900": to_u64(s.h_900)?,
            "m_900": opt_u64(s.m_900)?,
            "R_week": to_u64(s.r_week)?,
            "H_week": to_u64(s.h_week)?,
            "m_week": opt_u64(s.m_week)?,
            "min_useful": opt_u64(s.min_useful)?,
            "extra_bps": opt_u64(s.extra_bps)?,
            "free_after_extra_bps": opt_u64(s.free_after_extra_bps)?,
            "fit": s.fit,
        })),
        None => Ok(json!({
            "wait_ns": to_u64(wait)?,
            "workers": to_u64(workers)?,
            "total_ns": null,
            "cadence_ns": null,
            "R_900": null,
            "H_900": null,
            "m_900": null,
            "R_week": null,
            "H_week": null,
            "m_week": null,
            "min_useful": null,
            "extra_bps": null,
            "free_after_extra_bps": null,
            "fit": false,
        })),
    }
}

fn baseline_value(
    result: Option<&model::ScenarioResult>,
    credit: Option<&Credit>,
) -> Result<Value> {
    let mut value = scenario_value(result, 0, BASELINE_WORKERS)?;
    let map = value
        .as_object_mut()
        .ok_or_else(|| crate::order_check::bad("admission scenario object"))?;
    map.insert(
        "max_wait_m_ns".into(),
        json!(opt_u64(credit.map(|c| c.max_wait_m))?),
    );
    map.insert(
        "max_wait_full_ns".into(),
        json!(opt_u64(credit.map(|c| c.max_wait_full))?),
    );
    map.insert(
        "max_retry_pairs_per_million_due".into(),
        json!(opt_u64(credit.map(|c| c.retry))?),
    );
    Ok(value)
}

fn variant(
    row: &source::Row,
    case: &source::Case,
    rate: &source::Rate,
    profile: &source::Profile,
    limits: &source::Limits,
    split: bool,
) -> Result<Value> {
    let queued = &rate.queued;
    let slots = match queued.lanes {
        Some(p) => Some(plan::add(p, SPLIT_CLAIMS)?),
        None => None,
    };
    let claims = if split { Some(SPLIT_CLAIMS) } else { slots };
    let scratch = match slots {
        Some(n) => Some(plan::mul(
            plan::mul(plan::mul(2, n)?, case.g)?,
            plan::add(plan::add(row.pack, row.key)?, STAGE_EXTRA)?,
        )?),
        None => None,
    };
    let restart = match slots {
        Some(n) => Some(plan::mul(2, n)?),
        None => None,
    };
    let mut headroom: Option<model::Headroom> = None;
    let mut scenarios = [None, None, None, None];
    let mut credit: Option<Credit> = None;
    if let (Some(base), Some(slots), Some(c)) = (queued.ready(), slots, claims) {
        let extra_claims = plan::sub(c, 2)?;
        let h = model::headroom(
            extra_claims,
            u128::from(row.n),
            &base.base,
            limits,
            row.resident,
        )?;
        let resources_fit = h.limits_fit && h.memory_fit;
        let input = model::ModelInput {
            profile,
            p: base.lanes,
            slots,
            g: case.g,
            q: u128::from(rate.q),
            floor: base.floor,
            free: base.free,
            guarded_pack: row.guarded_pack,
            retry_bytes: rate.conflict_retry,
            split,
        };
        scenarios[0] = Some(model::scenario(&input, 0, BASELINE_WORKERS, resources_fit)?);
        scenarios[1] = Some(model::scenario(
            &input,
            WAIT_1MS,
            BASELINE_WORKERS,
            resources_fit,
        )?);
        scenarios[2] = Some(model::scenario(
            &input,
            WAIT_5MS,
            BASELINE_WORKERS,
            resources_fit,
        )?);
        scenarios[3] = Some(model::scenario(&input, 0, ONE_WORKER, resources_fit)?);
        if let Some(base) = scenarios[0].as_ref().filter(|s| s.fit) {
            let m = base
                .min_useful
                .ok_or_else(|| crate::order_check::bad("missing useful members"))?;
            let residual = base
                .free_after_extra_bps
                .ok_or_else(|| crate::order_check::bad("missing admission residual"))?;
            credit = Some(Credit {
                max_wait_m: model::max_wait(&input, m, resources_fit)?,
                max_wait_full: model::max_wait(&input, case.g, resources_fit)?,
                retry: model::retry_pairs(&input, m, base.h_900, base.h_week, residual)?,
            });
        }
        headroom = Some(h);
    }
    let fit = scenarios[0].as_ref().is_some_and(|s| s.fit);
    let headroom_fit = headroom
        .as_ref()
        .is_some_and(|h| h.limits_fit && h.memory_fit);
    let resources_fit = headroom_fit;
    let joint_device = case.clock && fit;
    let single_preparer_fit = if fit {
        plan::mul(
            u128::from(rate.q),
            plan::add(profile.prep_ns, profile.selector_ns)?,
        )? <= 2 * BUDGET_NS
    } else {
        false
    };
    let h = headroom.as_ref();
    Ok(json!({
        "displaced_claims": opt_u64(claims)?,
        "slots": opt_u64(slots)?,
        "scratch_bytes": opt_u64(scratch)?,
        "restart_roles": opt_u64(restart)?,
        "stalled_jobs": 1,
        "headroom_watches": opt_u64(h.map(|x| x.watches))?,
        "headroom_instances": opt_u64(h.map(|x| x.instances))?,
        "headroom_files": opt_u64(h.map(|x| x.files))?,
        "headroom_queue": opt_u64(h.map(|x| x.queue))?,
        "headroom_memory": opt_u64(h.map(|x| x.memory))?,
        "headroom_limits_fit": h.is_some_and(|x| x.limits_fit),
        "headroom_memory_fit": h.is_some_and(|x| x.memory_fit),
        "headroom_fit": headroom_fit,
        "resources_fit": resources_fit,
        "fit": fit,
        "joint_device": joint_device,
        "single_preparer_fit": single_preparer_fit,
        "baseline": baseline_value(scenarios[0].as_ref(), credit.as_ref())?,
        "wait_1ms": scenario_value(scenarios[1].as_ref(), WAIT_1MS, BASELINE_WORKERS)?,
        "wait_5ms": scenario_value(scenarios[2].as_ref(), WAIT_5MS, BASELINE_WORKERS)?,
        "one_worker": scenario_value(scenarios[3].as_ref(), 0, ONE_WORKER)?,
    }))
}

pub(in crate::order_check) fn compare(prior: &Value) -> Result<Value> {
    let source = source::parse(prior)?;
    let mut rows = Vec::with_capacity(source.rows.len() * 24);
    for row in &source.rows {
        let profile = &source.profiles[row.dense as usize];
        for case in &row.cases {
            for (name, rate) in [("low", &case.low), ("high", &case.high)] {
                let queued = &rate.queued;
                rows.push(json!({
                    "dense": row.dense,
                    "pb": row.pb,
                    "n": row.n,
                    "g": case.size,
                    "rate": name,
                    "q": rate.q,
                    "prep_ns": to_u64(profile.prep_ns)?,
                    "selector_ns": to_u64(profile.selector_ns)?,
                    "tail_ns": to_u64(profile.tail_ns)?,
                    "cut_ns": to_u64(profile.cut_ns)?,
                    "pack_bytes": to_u64(row.pack)?,
                    "key_bytes": to_u64(row.key)?,
                    "guarded_pack_bytes": to_u64(row.guarded_pack)?,
                    "conflict_retry_bytes": to_u64(rate.conflict_retry)?,
                    "resident_budget": to_u64(row.resident)?,
                    "clock_fit": case.clock,
                    "required_lanes": opt_u64(queued.lanes)?,
                    "min_members": opt_u64(queued.min_members)?,
                    "free_after_bps": opt_u64(queued.free_after)?,
                    "d059_resources_fit": queued.resources_fit,
                    "d059_deadlines_fit": queued.deadlines_fit,
                    "d059_cut_fit": queued.cut_fit,
                    "d059_selector_fit": queued.selector_fit,
                    "d059_workers_fit": queued.workers_fit,
                    "base_headroom_watches": opt_u64(queued.headroom_watches)?,
                    "base_headroom_instances": opt_u64(queued.headroom_instances)?,
                    "base_headroom_files": opt_u64(queued.headroom_files)?,
                    "base_headroom_memory": opt_u64(queued.headroom_memory)?,
                    "split": variant(row, case, rate, profile, &source.limits, true)?,
                    "pool": variant(row, case, rate, profile, &source.limits, false)?,
                }));
            }
        }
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
        "profiles": [
            {
                "dense": false,
                "prep_ns": to_u64(source.profiles[0].prep_ns)?,
                "selector_ns": to_u64(source.profiles[0].selector_ns)?,
                "tail_ns": to_u64(source.profiles[0].tail_ns)?,
                "cut_ns": to_u64(source.profiles[0].cut_ns)?,
                "events": source.profiles[0].events,
            },
            {
                "dense": true,
                "prep_ns": to_u64(source.profiles[1].prep_ns)?,
                "selector_ns": to_u64(source.profiles[1].selector_ns)?,
                "tail_ns": to_u64(source.profiles[1].tail_ns)?,
                "cut_ns": to_u64(source.profiles[1].cut_ns)?,
                "events": source.profiles[1].events,
            },
        ],
        "assumptions": [
            "D060 admission pricing over the internally verified D059 retirement receipt: 40 inherited rows x 12 group sizes g x 2 rates q in input order, flat by dense,pb,n,g,rate,q.",
            "Independent per-profile maxima over the queued arm windows and events: prep=foreground-selector, selector=selector, tail=occupied-selector (post includes dispatch), cut=cut. D059 queued required_lanes, resources_fit, deadlines_fit, cut_fit, selector_fit and workers_fit are inherited; credit_fit and schedule_fit are not. Null lane or any inherited infeasibility is an explicit no fit without credit.",
            "Both split and pool use N=P+4 slots, scratch=2*N*g*(pack+key+8192), 2*N restart roles and one stalled job. Split claims C=4 displaced pairs; pool claims C=N. Headroom adds (C-2) claims of 32 watches, 4 instances, 16 files and 262144*n bytes to D059 queued headroom, recomputes queue=max(16,ceil(watches/instances)) and bounds unchanged limits and resident_budget.",
            "For wait d and W workers total=prep+selector+tail+d and cadence=max(2*cut,selector,ceil(tail/W),ceil((prep+selector+d)/P), split?ceil((selector+tail)/3):ceil(total/(N-1))). For horizon s in 900 and 604800, R=0 when B*s<total else 1+floor((B*s-total)/cadence), H=floor(R/(P*g))*P+max(0,R%(P*g)-P*(g-1)), and m=max(D059 floor,ceil(q*s/(2*H))). Require m<=g and residual=free_after-ceil(q*guarded_pack*(g-m)/m)>=0. Baseline is d=0 W=2; also d=1ms,5ms W=2 and d=0 W=1.",
            "For baseline fit, check the maximum integer waits at m and g and require the next nanosecond to fail. Retry pairs per million due use the smaller of spare whole groups and affordable retries of 2*g roles at each deadline. joint_device adds the clock screen. single_preparer_fit additionally requires the rate to fit one foreground lane.",
        ],
    }))
}
