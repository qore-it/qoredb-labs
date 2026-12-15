//! The one recorded packing observation: offline audits of the control, the
//! anchored copy and the single-file copy must all report the same history.
use super::super::{Result, Run, ensure};
use super::control::Control;
use super::fixture::Fixture;
use super::independent::Independent;
use super::recovery::Recovery;
use super::temporal::Temporal;
use crate::check_store::packing as evidence;
use serde_json::Value;

pub(super) struct Facts<'a> {
    pub control: &'a Control,
    pub independent: &'a Independent,
    pub temporal: &'a Temporal,
    pub recovery: &'a Recovery,
}

fn audit(run: &mut Run<'_>, root: &str, dir: Option<&str>) -> Result<Value> {
    let mut args = vec!["audit".into(), root.into(), "--rows=256".into()];
    if let Some(dir) = dir {
        args.push("--tier-dir".into());
        args.push(dir.into());
    }
    let value = run.cmd(args)?.0;
    ensure(
        value["transactions"] == serde_json::json!(evidence::HEAD)
            && value["events"] == serde_json::json!(evidence::HEAD)
            && value.get("next") == Some(&Value::Null),
        "an audit page did not finish the packed history",
    )?;
    Ok(value)
}

fn same(left: &Value, right: &Value, what: &str) -> Result<()> {
    ensure(left == right, &format!("{what} audits to another history"))
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    facts: &Facts<'_>,
) -> Result<evidence::Observation> {
    let control = audit(run, &f.control, Some(&f.control_dir))?;
    let independent = audit(run, &f.independent, Some(&f.independent_dir))?;
    let routed = audit(run, &f.temporal, Some(&f.temporal_dir))?;
    let local = audit(run, &f.local, None)?;
    ensure(
        control["decoded_bytes"] == facts.control.sealed.decoded_bytes
            && control["logical_payload_bytes"] == 2048 * evidence::HEAD
            && control["cut"]["store_id"] == serde_json::json!(f.store),
        "compact control changed the logical charge or identity",
    )?;
    same(&control, &independent, "the independent copy")?;
    same(&control, &routed, "the anchored copy")?;
    same(&control, &local, "the single-file anchored copy")?;

    let observation = evidence::Observation {
        rows: evidence::ROWS,
        head: evidence::HEAD,
        through: evidence::HEAD,
        ranges: evidence::RANGES,
        control_stored: facts.control.stored,
        control_frames: facts.control.won.len() as u64,
        independent_stored: facts.independent.stored,
        independent_input: facts.independent.status.input_bytes,
        independent_output: facts.independent.status.output_bytes,
        independent_frames: facts.independent.won.len() as u64,
        temporal_stored: facts.temporal.stored,
        temporal_input: facts.temporal.status.input_bytes,
        temporal_output: facts.temporal.status.output_bytes,
        temporal_frames: facts
            .temporal
            .won
            .iter()
            .filter(|frame| frame.anchor.is_none())
            .count() as u64,
        temporal_records: facts
            .temporal
            .won
            .iter()
            .filter(|frame| frame.anchor.is_some())
            .count() as u64,
        anchor_bytes: facts.temporal.status.anchor_bytes,
        anchor_stored: facts.temporal.anchors,
        anchor_spans: facts.temporal.spans,
        dependent_read_bytes: facts.temporal.point_bytes,
        independent_lengths: std::array::from_fn(|i| facts.independent.won[i].stored),
        temporal_lengths: std::array::from_fn(|i| facts.temporal.won[i].stored),
        unchanged: facts.temporal.status.unchanged,
        batches: facts.temporal.status.batches,
        answers: facts.control.answers.len() as u64,
        independent_answers: facts.independent.answers.len() as u64,
        temporal_answers: facts.temporal.answers.len() as u64,
        replay_checks: evidence::HEAD,
        reopened_batches: facts.recovery.reopened_batches,
        reopened_records: facts.recovery.reopened_records,
        reopened_stored: facts.recovery.reopened_stored,
        disabled_stored: facts.recovery.disabled_stored,
        disabled_layout: facts.recovery.disabled_layout,
        restored_stored: facts.recovery.restored_stored,
        restored_layout: facts.recovery.restored_layout,
        refusals: evidence::REFUSALS,
    };
    evidence::validate(true, Some(observation))?;
    Ok(observation)
}
