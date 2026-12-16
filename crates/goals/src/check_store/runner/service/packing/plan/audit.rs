//! The one recorded plan observation: all six representations audit the same
//! history and the measured lengths satisfy the documented decision.
use super::super::super::{Result, Run, ensure, invalid};
use super::control::Control;
use super::decision::Decision;
use super::first::First;
use super::fixture::Fixture;
use super::recovery::Recovery;
use crate::check_store::packing_plan::{self as evidence, Observation};
use serde_json::Value;

pub(super) struct Facts<'a> {
    pub control: &'a Control,
    pub first: &'a First,
    pub planned: &'a Decision,
    pub adaptive: &'a Decision,
    pub cold: &'a Decision,
    pub recovery: &'a Recovery,
}

fn audit(run: &mut Run<'_>, root: &str, dir: &str) -> Result<Value> {
    let value = run
        .cmd(vec![
            "audit".into(),
            root.into(),
            "--rows=256".into(),
            "--tier-dir".into(),
            dir.into(),
        ])?
        .0;
    ensure(
        value["transactions"] == serde_json::json!(evidence::HEAD)
            && value["events"] == serde_json::json!(evidence::HEAD)
            && value.get("next") == Some(&Value::Null),
        "a plan audit did not finish the history",
    )?;
    Ok(value)
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, facts: &Facts<'_>) -> Result<Observation> {
    let mut pages = Vec::new();
    for (index, name) in [
        (&f.compact, &f.dirs[0]),
        (&f.control, &f.dirs[1]),
        (&f.temporal, &f.dirs[2]),
        (&f.planned, &f.dirs[3]),
        (&f.adaptive, &f.dirs[4]),
        (&f.cold, &f.dirs[5]),
    ]
    .into_iter()
    .enumerate()
    {
        let page = audit(run, name.0, name.1)?;
        if let Some(previous) = pages.first() {
            ensure(
                page == *previous,
                &format!("plan audit {index} is another history"),
            )?;
        }
        pages.push(page);
    }
    ensure(
        pages[0]["logical_payload_bytes"] == serde_json::json!(3_600 * evidence::HEAD),
        "a plan copy changed the logical payload charge",
    )?;
    ensure(
        facts.recovery.audit == pages[3],
        "the recovered plan audit changed the history",
    )?;
    ensure(
        facts.control.answers.len() == evidence::ANSWERS
            && facts.planned.answers.len() == evidence::ANSWERS
            && facts.adaptive.answers.len() == evidence::ANSWERS
            && facts.cold.answers.len() == evidence::ANSWERS,
        "a plan representation did not answer every replayed point",
    )?;
    let first_gain = facts.control.dense_lengths[1]
        .checked_sub(facts.first.lengths[1])
        .ok_or_else(|| invalid("the first link expanded"))?;
    let last_gain = facts.control.dense_lengths[2]
        .checked_sub(facts.adaptive.lengths[2])
        .ok_or_else(|| invalid("the last link expanded"))?;
    let observation = Observation {
        rows: evidence::ROWS,
        hot_rows: evidence::HOT_ROWS,
        head: evidence::HEAD,
        through: evidence::THROUGH,
        ranges: evidence::RANGES,
        compact_stored: facts.control.compact_stored,
        compact_lengths: facts.control.compact_lengths,
        dense_stored: facts.control.dense_stored,
        dense_lengths: facts.control.dense_lengths,
        temporal_stored: facts.first.stored,
        temporal_lengths: facts.first.lengths,
        planned: facts.planned.plan,
        planned_lengths: facts.planned.lengths,
        adaptive: facts.adaptive.plan,
        adaptive_lengths: facts.adaptive.lengths,
        cold: facts.cold.plan,
        cold_lengths: facts.cold.lengths,
        late: facts.adaptive.plan_after,
        first_gain,
        last_gain,
        planned_middle_spans: facts.planned.middle_spans,
        adaptive_middle_spans: facts.adaptive.middle_spans,
        adaptive_last_spans: facts
            .adaptive
            .last_spans
            .ok_or_else(|| invalid("missing last span"))?,
        answers: evidence::ANSWERS,
        recovered: facts.recovery.plan,
        recovered_layout: facts.recovery.layout,
        disabled: facts.recovery.disabled,
        audits: evidence::AUDITS,
        refusals: evidence::REFUSALS,
    };
    evidence::validate(true, Some(observation))?;
    Ok(observation)
}
