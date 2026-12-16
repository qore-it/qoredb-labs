//! The arm's measured control, repair and restart charges, re-derived.
use super::super::arithmetic::{Res, add, field, mul, rate, require, text};
use super::{
    Basis, CONTROL_GROUPS, CONTROL_REQUIRED, CONTROL_SOURCE, Control, MARKER_VISITS, PROOF,
    PROOF_VISITS, Repair, Restart,
};
use serde_json::Value;

pub(super) fn load(pricing: &Value, basis: &Basis) -> Res<(Control, Repair)> {
    let control = pricing
        .get("control")
        .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing control price".into()))?;
    require(
        text(control.get("source"), "control source")? == CONTROL_SOURCE,
        "the control price must be the checked rescheduled arm",
    )?;
    let control = Control {
        shared: field(control.get("shared_bps"), "control shared rate")?,
        link: field(control.get("link_bps"), "control link rate")?,
        cold: field(control.get("cold_open_bytes"), "control cold open")?,
        catalog: field(control.get("catalog_bytes_per_sweep"), "control catalog")?,
        route: field(control.get("route_bytes"), "control route bytes")?,
        peak: field(control.get("peak_link_bytes"), "control peak link")?,
        group_bytes: field(control.get("group_bytes"), "control group bytes")?,
        stored: field(control.get("stored_bytes"), "control coded bytes")?,
        sample: field(control.get("repair_sample_bytes"), "control repair sample")?,
        return_sample: field(control.get("return_sample_bytes"), "control return sample")?,
        point_bps: field(control.get("point_bps"), "control point rate")?,
        phase: field(control.get("repair_phase_bps"), "control repair phase")?,
        return_phase: field(control.get("return_phase_bps"), "control return phase")?,
        audit_replay: field(
            control.get("audit_replay_phase_bps"),
            "control audit replay",
        )?,
        slowest_repair_us: control.get("slowest_repair_us").and_then(Value::as_u64),
        restart_us: control.get("restart_us").and_then(Value::as_u64),
    };
    require(
        control.cold > 0 && control.catalog > 0 && control.route > 0 && control.peak > 0,
        "the control arm must carry a cold open, catalog, route and peak",
    )?;
    require(
        add(
            &[control.stored, control.cold, control.catalog],
            "control repair sample",
        )? == control.sample,
        "the control repair sample is not its body, bind and catalog",
    )?;
    require(
        mul(CONTROL_GROUPS, control.group_bytes, "control body")? == control.stored,
        "the control coded body is not its group count times the group size",
    )?;
    require(
        add(
            &[
                mul(CONTROL_REQUIRED, control.group_bytes, "control return body")?,
                control.catalog,
            ],
            "control return sample",
        )? == control.return_sample,
        "the control return sample is not its donors and catalog",
    )?;
    require(
        rate(
            control.sample,
            basis.history,
            basis.logical,
            basis.repair_seconds,
        )? == control.phase
            && rate(
                control.return_sample,
                basis.history,
                basis.logical,
                basis.audit_seconds - basis.repair_seconds,
            )? == control.return_phase
            && rate(
                control.peak,
                basis.history,
                basis.logical,
                basis.repair_seconds,
            )? == control.link,
        "the recorded control phases are not reproducible",
    )?;
    require(
        add(
            &[
                basis.movement,
                basis.scan,
                control.point_bps,
                control.audit_replay,
                control.phase.max(control.return_phase),
            ],
            "control shared rate",
        )? == control.shared,
        "the recorded control shared rate is not reproducible",
    )?;

    let repair = pricing
        .get("repair")
        .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing repair price".into()))?;
    let cold_open = field(repair.get("cold_open_bytes"), "cold open")?;
    let cold_record = field(repair.get("cold_record_bytes"), "cold record walk")?;
    let cold_read = field(repair.get("cold_read_bytes"), "cold boundary read")?;
    let seal = field(repair.get("seal_bytes"), "seal bytes")?;
    let repair = Repair {
        cold_open,
        cold_record,
        sample: field(repair.get("sample_bytes"), "repair sample")?,
        return_sample: field(repair.get("return_sample_bytes"), "return sample")?,
        phase: field(repair.get("phase_bps"), "repair phase")?,
        return_phase: field(repair.get("return_phase_bps"), "return phase")?,
        audit_replay: field(repair.get("audit_replay_phase_bps"), "audit replay")?,
        foreground: field(repair.get("foreground_bps"), "foreground rate")?,
    };
    require(
        add(
            &[basis.movement, basis.scan, basis.point_bps],
            "foreground rate",
        )? == repair.foreground,
        "the foreground rate is not movement, scan and point",
    )?;
    require(
        cold_record > 0 && cold_read > 0 && seal > 0,
        "the prototype bind must carry a record walk, cold reads and a seal",
    )?;
    require(
        add(
            &[
                cold_record,
                cold_read,
                seal,
                mul(MARKER_VISITS, control.route, "marker visits")?,
                mul(PROOF_VISITS, PROOF, "boundary proofs")?,
            ],
            "prototype cold open",
        )? == cold_open,
        "the prototype cold open is not its record walk, reads, seal and visits",
    )?;
    require(
        add(&[basis.stored, cold_open, control.catalog], "repair sample")? == repair.sample,
        "the repair sample is not the coded body, bind and catalog",
    )?;
    require(
        add(
            &[
                mul(basis.required, basis.group_bytes, "return body")?,
                control.catalog,
                cold_open,
            ],
            "return sample",
        )? == repair.return_sample,
        "the return sample is not its donors, catalog and bind",
    )?;
    require(
        rate(
            repair.sample,
            basis.history,
            basis.logical,
            basis.repair_seconds,
        )? == repair.phase
            && rate(
                repair.return_sample,
                basis.history,
                basis.logical,
                basis.audit_seconds - basis.repair_seconds,
            )? == repair.return_phase,
        "the recorded repair phases are not reproducible",
    )?;
    require(
        repair.audit_replay == control.audit_replay,
        "the arm and control disagree on the independent audit replay",
    )?;
    require(
        add(
            &[
                repair.foreground,
                repair.audit_replay,
                repair.phase.max(repair.return_phase),
            ],
            "arm shared rate",
        )? == field(pricing.get("shared_bps"), "arm shared rate")?,
        "the recorded arm shared rate is not reproducible",
    )?;
    require(
        rate(
            basis.peak,
            basis.history,
            basis.logical,
            basis.repair_seconds,
        )? == field(pricing.get("link_bps"), "arm link rate")?,
        "the recorded arm link rate is not reproducible",
    )?;
    if basis.groups == CONTROL_GROUPS {
        require(
            basis.group_bytes == control.group_bytes && basis.peak == control.peak,
            "the four-group arm must price the same media as its control",
        )?;
    }
    Ok((control, repair))
}

pub(super) fn restart(raw: &Value) -> Res<Restart> {
    let restart = raw
        .get("restart")
        .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing measured restart".into()))?;
    let first = restart
        .get("first")
        .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing first restart call".into()))?;
    let measured = Restart {
        extra_bytes: field(restart.get("extra_bytes"), "restart repeat bytes")?,
        first_us: field(first.get("elapsed_us"), "first restart call")?,
        first_missing: field(first.get("missing"), "first restart missing files")?,
        complete_first_page: restart
            .get("complete_first_page")
            .and_then(Value::as_bool)
            .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing restart boundary".into()))?,
        from_zero_us: restart
            .pointer("/from_zero/elapsed_us")
            .and_then(Value::as_u64),
        resumed_us: restart
            .pointer("/resumed/elapsed_us")
            .and_then(Value::as_u64),
    };
    require(
        measured.extra_bytes > 0 && measured.first_us > 0,
        "the measured restart must carry repeated work and an elapsed time",
    )?;
    Ok(measured)
}
