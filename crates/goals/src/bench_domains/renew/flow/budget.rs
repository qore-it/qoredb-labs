//! Price separate channels without inferring independence from a byte count.
use super::super::pricing::arithmetic;
mod model;

#[cfg(test)]
mod tests;

use arithmetic::{Res, add, fraction, mul, rate, require, scale};
use model::{Arm, RESERVE_DEN, RESERVE_NUM};
use serde_json::{Value, json};

/// A fixed digest envelope plus one 77-byte proof per target file.
const DIGEST_BASE: u64 = 112;
const DIGEST_PER_FILE: u64 = 77;
/// The matched reader ships the whole prefix with 45 bytes of framing per file.
const RAW_BASE: u64 = 112;
const RAW_PER_FILE: u64 = 45;
const RESULT_SCHEMA: &str = "qoredb-goals/renewal-budget/v1";

fn shared(arm: &Arm, sample: u64, foreground: u64, audit: u64, handback: u64) -> Res<(u64, u64)> {
    let phase = rate(sample, arm.history, arm.logical, arm.repair_seconds)?;
    let total = add(&[foreground, audit, phase.max(handback)], "shared rate")?;
    Ok((phase, total))
}

/// Price the trusted-reader arm against its own replayed 4/2 measurements.
pub(super) fn price(
    arm: &Value,
    files: u64,
    late: bool,
    point_target_bytes: u64,
    ordinary_peak: u64,
) -> Res<Value> {
    let arm = Arm::load(arm)?;
    require(
        files > 0,
        "the target prefix must contain at least one file",
    )?;
    require(
        point_target_bytes > 0,
        "a degraded target point pass must read target shard bytes",
    )?;
    require(
        ordinary_peak > 0,
        "the ordinary helper's directed load must be charged",
    )?;

    let prefix = if late {
        arm.full_prefix()
    } else {
        arm.short_prefix()
    };
    let digest_wire = add(
        &[DIGEST_BASE, mul(DIGEST_PER_FILE, files, "digest wire")?],
        "digest wire",
    )?;
    let raw_wire = add(
        &[RAW_BASE, mul(RAW_PER_FILE, files, "raw wire")?, prefix],
        "raw wire",
    )?;

    let old = if late {
        arm.samples.terminal
    } else {
        arm.samples.verified
    };
    let digest_sample = arm.replace(old, prefix, digest_wire, "digest sample")?;
    let raw_sample = arm.replace(old, prefix, raw_wire, "raw sample")?;

    let (_, direct_bps) = shared(&arm, old, arm.foreground, arm.audit, arm.handback)?;
    let (_, normal_bps) = shared(
        &arm,
        arm.samples.normal,
        arm.foreground,
        arm.audit,
        arm.handback,
    )?;
    let (_, raw_bps) = shared(&arm, raw_sample, arm.foreground, arm.audit, arm.handback)?;
    let (repair_phase, digest_bps) =
        shared(&arm, digest_sample, arm.foreground, arm.audit, arm.handback)?;

    let two_h = mul(2, arm.group_bytes, "target write and read-back")?;
    let local_bytes = add(&[two_h, prefix], "target-local bytes")?;
    let local_floor = rate(local_bytes, arm.history, arm.logical, arm.repair_seconds)?;
    let target_point = scale(
        point_target_bytes,
        arm.point_rate,
        arm.logical,
        "target point rate",
    )?;
    let local_enrollment = scale(
        arm.group_bytes,
        arm.growth,
        arm.logical,
        "one group's concurrent enrollment",
    )?;
    let local_demand = add(
        &[
            local_floor.max(arm.handback),
            target_point,
            arm.nonpoint,
            arm.audit,
            local_enrollment,
        ],
        "target-local demand",
    )?;
    let local_capacity = scale(local_demand, 5, 4, "local capacity with reserve")?;

    let collapsed_sample = add(&[digest_sample, prefix], "collapsed renewal sample")?;
    let (_, collapsed_bps) = shared(
        &arm,
        collapsed_sample,
        arm.foreground,
        arm.audit,
        arm.handback,
    )?;

    let proofs = if late {
        arm.record_walk
    } else {
        arm.first_record
    };
    let ordinary_sample = add(
        &[
            arm.control_body,
            mul(2, arm.control_bind, "ordinary binds")?,
            arm.sweep,
            mul(2, prefix, "ordinary target and helper")?,
            proofs,
        ],
        "ordinary targeted sample",
    )?;
    if !late {
        require(
            arm.ordinary_recorded
                .is_none_or(|recorded| recorded == ordinary_sample),
            "the early ordinary price disagrees with the recorded control",
        )?;
    }
    let (_, ordinary_bps) = shared(
        &arm,
        ordinary_sample,
        arm.foreground,
        arm.control_audit,
        arm.control_return,
    )?;
    let ordinary_link = rate(ordinary_peak, arm.history, arm.logical, arm.repair_seconds)?;

    let usable_shared = fraction(
        arm.shared_budget,
        RESERVE_NUM,
        RESERVE_DEN,
        "usable shared budget",
    )?;
    let usable_link = fraction(
        arm.link_budget,
        RESERVE_NUM,
        RESERVE_DEN,
        "usable link budget",
    )?;
    let quarter_link = fraction(arm.link_budget, 1, RESERVE_DEN, "quarter-rate helper")?;
    let half_link = fraction(arm.link_budget, 2, RESERVE_DEN, "half-rate helper")?;
    let shared_150 = fraction(arm.shared_budget, 6, 5, "1.5x usable shared")?;
    let link_150 = fraction(arm.link_budget, 6, 5, "1.5x usable link")?;
    let quarter_150 = fraction(arm.link_budget, 3, 10, "1.5x quarter link")?;

    let with_enrollment = add(
        &[digest_bps, arm.enrollment],
        "digest with concurrent enrollment",
    )?;
    let fits_1x = with_enrollment <= usable_shared && arm.link_bps <= usable_link;
    let fits_150 = with_enrollment <= shared_150 && arm.link_bps <= link_150;
    let fits_quarter_link = arm.link_bps <= quarter_link;
    let fits_quarter_150 = arm.link_bps <= quarter_150;
    let fits_half_link = arm.link_bps <= half_link;

    let direct_total = add(&[direct_bps, arm.enrollment], "direct with enrollment")?;
    let collapsed_total = add(
        &[collapsed_bps, arm.enrollment],
        "collapsed with enrollment",
    )?;
    let best = ordinary_bps.min(direct_total);
    let extra_shared = scale(best.max(usable_shared), 5, 4, "shared control capacity")?
        .saturating_sub(scale(
            with_enrollment.max(usable_shared),
            5,
            4,
            "shared candidate capacity",
        )?);
    let break_even_ppm =
        u64::try_from(u128::from(extra_shared) * 1_000_000 / u128::from(local_capacity))
            .map_err(|_| qoredb_goals::GoalError::Invalid("break-even ratio overflow".into()))?;

    let schedule = if late {
        "terminal_recheck"
    } else {
        "verified_restart"
    };
    let measures = json!({
        "schema": RESULT_SCHEMA,
        "planning_only": true,
        "independence_proven": false,
        "qualification": "none",
        "deployment_effect": "none",
        "late": late,
        "files": files,
        "direct_plan": schedule,
        "group_bytes": arm.group_bytes,
        "prefix_bytes": prefix,
        "prefix_proof_bytes": proofs,
        "digest_wire_bytes": digest_wire,
        "raw_wire_bytes": raw_wire,
        "digest_sample_bytes": digest_sample,
        "raw_sample_bytes": raw_sample,
        "collapsed_sample_bytes": collapsed_sample,
        "ordinary_sample_bytes": ordinary_sample,
        "direct_bps": direct_bps,
        "normal_bps": normal_bps,
        "raw_bps": raw_bps,
        "digest_bps": digest_bps,
        "collapsed_bps": collapsed_bps,
        "ordinary_bps": ordinary_bps,
        "ordinary_link_bps": ordinary_link,
    });
    let rates = json!({
        "with_enrollment_bps": with_enrollment,
        "direct_with_enrollment_bps":direct_total,
        "collapsed_with_enrollment_bps":collapsed_total,
        "enrollment_bps": arm.enrollment,
        "local_floor_bps": local_floor,
        "local_demand_bps": local_demand,
        "local_capacity_bps": local_capacity,
        "local_enrollment_bps": local_enrollment,
        "target_point_bps": target_point,
        "foreground_bps": arm.foreground,
        "growth_bps": arm.growth,
        "handback_bps": arm.handback,
        "audit_bps": arm.audit,
        "repair_phase_bps": repair_phase,
        "link_bps": arm.link_bps,
    });
    let screens = json!({
        "usable_shared_bps": usable_shared,
        "usable_link_bps": usable_link,
        "quarter_link_bps": quarter_link,
        "half_link_bps": half_link,
        "fits_1x": fits_1x,
        "fits_150": fits_150,
        "direct_fits_150":direct_total<=shared_150 && arm.link_bps<=link_150,
        "collapsed_fits_150":collapsed_total<=shared_150 && arm.link_bps<=link_150,
        "ordinary_fits_150":ordinary_bps<=shared_150 && ordinary_link<=link_150,
        "fits_quarter_link": fits_quarter_link,
        "fits_quarter_150": fits_quarter_150,
        "fits_half_link": fits_half_link,
        "ordinary_fits_1x": ordinary_bps <= usable_shared && ordinary_link <= usable_link,
        "ordinary_fits_quarter_link": ordinary_link <= quarter_link,
        "ordinary_fits_half_link": ordinary_link <= half_link,
        "break_even": {
            "extra_shared_bps": extra_shared,
            "local_capacity_bps": local_capacity,
            "price_ratio_ppm": break_even_ppm,
            "local_must_be_cheaper_per_bps": break_even_ppm < 1_000_000,
        },
        "notes": [
            "logical byte prices from one replayed local arm; no device, network or placement is measured",
            "the digest arm fits shared only if the target recheck leaves the shared channel and still pays 2H plus the prefix locally",
            "enrollment is charged concurrently at the retained growth rate and is not a claim that repeated enrollment is affordable",
            "target sensitivity assigns all movement, scan and audit, target point and enrollment shares, and the larger of target repair or full handback to one worker",
            "break-even compares saved shared provision above 1x against buying the entire local path; helper prices are separate",
            "no qualification, cross-site decision or production change follows from this price",
        ],
    });
    let mut out = serde_json::Map::new();
    for part in [measures, rates, screens] {
        if let Value::Object(map) = part {
            out.extend(map);
        }
    }
    Ok(Value::Object(out))
}
