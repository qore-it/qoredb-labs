//! Keep quiet groups, active detection and split work in the service budget.
use super::super::pricing::arithmetic::{add, fraction, mul, rate, scale};
use super::*;

pub(super) fn assess(arm: &Value, prior: &Value) -> Result<Value> {
    let p = &arm["pricing"];
    let b = &p["budget"];
    let base = &prior["pricing"];
    let m = &base["evidence"]["arm"];
    let h = number(p, "group_bytes")?;
    let history = number(b, "history_bytes")?;
    let logical = number(m, "logical_bytes")?;
    let repair = number(b, "repair_seconds")?;
    let handback = number(b, "audit_seconds")?
        .checked_sub(repair)
        .ok_or_else(|| invalid("invalid audit window"))?;
    let f = &p["foreground"];
    let detached = add(
        &[number(f, "sum_bps")?, number(f, "audit_replay_bps")?],
        "foreground and audit",
    )?;
    let c = &base["charges"];
    let control = &base["control"];
    let catalog = number(control, "catalog_bytes_per_sweep")?;
    let bind = number(c, "bind_bytes")?;
    let walk = add(
        &[catalog, number(c, "directory_bytes")?],
        "catalog and witnesses",
    )?;
    let quiet = mul(
        4,
        add(&[h, walk], "quiet target")?,
        "two extra groups, two sweeps",
    )?;
    let probe = add(
        &[
            number(c, "sweep_overhead_bytes")?,
            number(&base["interrupt"], "first_route_bytes")?,
            number(&base["interrupt"], "first_witness_bytes")?,
        ],
        "device survey",
    )?;
    let survey = mul(2, probe, "two surveys")?;
    let restore = add(
        &[
            mul(2, h, "return pieces")?,
            bind,
            37,
            catalog,
            number(c, "route_bytes")?,
        ],
        "handback bytes",
    )?;
    let baseline = number(&p["single"]["worst"], "sample_bytes")?;
    let window = |now: u64, later: u64| -> Result<Value> {
        let first = rate(
            add(&[baseline, now], "recovery volume")?,
            history,
            logical,
            repair,
        )?;
        let second = rate(
            add(&[restore, later], "return volume")?,
            history,
            logical,
            handback,
        )?;
        let shared = add(&[detached, first.max(second)], "whole coverage")?;
        let fits = shared <= number(b, "usable_shared_150_bps")?
            && number(&p["single"], "link_bps")? <= number(b, "quarter_link_150_bps")?;
        Ok(
            json!({"repair_phase_bps":first,"return_phase_bps":second,"shared_bps":shared,"fits_slow_150":fits}),
        )
    };
    let blind = window(quiet, 0)?;
    let bounded = window(survey, quiet)?;
    let lost = window(add(&[survey, quiet], "no useful survey")?, 0)?;
    let split = add(
        &[
            number(&p["split"], "sample_bytes")?,
            bind,
            mul(
                2,
                number(&arm["build"]["build"], "seal_bytes")?,
                "seal write and readback",
            )?,
        ],
        "split and bind",
    )?;
    let on_growth = scale(
        split,
        number(&base["budget"], "growth_payload_bps")?,
        logical,
        "continuous split",
    )?;
    let together = add(
        &[number(&bounded, "shared_bps")?, on_growth],
        "split and priority",
    )?;
    let point = number(&base["budget"], "point_payload_bps")?;
    let calls = number(&arm["probe"]["probe"]["point_cells"], "reads")?;
    let points = scale(calls, point, logical, "point syscalls")?;
    let space = number(arm, "allocated_bytes")?;
    let files = number(p, "files")?;
    let full = scale(files, history, logical, "projected files")?;
    let bytes = scale(space, history, logical, "projected allocation")?;
    let link = number(&p["single"], "link_bps")?;
    let cap = fraction(number(b, "link_bps")?, 3, 10, "slow link")?;
    Ok(
        json!({"lanes":arm["lanes"],"blind":blind,"priority":bounded,"no_signal":lost,
        "quiet_bytes":quiet,"survey_bytes":survey,"split_including_bind_bytes":split,
        "split_on_growth_bps":on_growth,"joint_split_bps":together,
        "joint_split_fits_slow_150":together<=number(b,"usable_shared_150_bps")? && link<=cap,
        "projected_slot_bytes":bytes,"projected_slot_files":full,"point_read_calls_per_s":points,
        "planning_only":true,"qualification":"none","assumptions":[
            "two sweeps with one group absent; two other groups on both passes remain payable",
            "priority assumes a complete single-device loss and a retained retry hint; move quiet sweeps to the handback window, do not drop them",
            "no signal keeps all sweeps in the replacement window and adds both probes",
            "aggregate slot allocation and files repeat the measured layout at constant density; no metadata or device price is implied"]}),
    )
}
