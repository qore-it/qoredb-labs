//! Query, boundary and fork comparisons against the cold replay.
use serde_json::{Value, json};

use super::journal::{Counters, ForkState};
use super::{fixture, model, oracle};

pub(super) fn query_checks(
    state: &model::State,
    oracle: &oracle::Snapshot,
    index: usize,
    c: &mut Counters,
) -> Result<Value, String> {
    let epoch = state.policy.epoch;
    let cut = state.through;
    let mut points = 0u32;
    for key in fixture::point_keys(index) {
        let live = state.point(epoch, cut, key)?;
        let cold = oracle.point(epoch, cut, key)?;
        if live != cold {
            return Err(format!("point mismatch at key {key}"));
        }
        c.point_reads += 1;
        points += 1;
    }
    let mut range_rows = 0u32;
    for window in fixture::range_windows(index) {
        let live = state.range(epoch, cut, (1, 13), window)?;
        let cold = oracle.range(epoch, cut, (1, 13), window)?;
        if live != cold {
            return Err(format!("range mismatch at {window:?}"));
        }
        c.range_reads += 1;
        range_rows += live.len() as u32;
    }
    let mut search_hits = 0u32;
    for terms in fixture::search_terms(index) {
        let live = state.search(epoch, cut, &terms, 5)?;
        let cold = oracle.search(epoch, cut, &terms, 5)?;
        if live != cold {
            return Err(format!("search mismatch at {terms:?}"));
        }
        c.ranked_searches += 1;
        search_hits += live.len() as u32;
    }
    let mut boundary_checks = 0u32;
    for key in [1u16, 13] {
        if state.point(epoch, 0, key)? != oracle.point(epoch, 0, key)? {
            return Err("cut-zero boundary".into());
        }
        c.point_reads += 1;
        boundary_checks += 1;
    }
    if state.search(epoch, cut, &["alpha"], 0)? != oracle.search(epoch, cut, &["alpha"], 0)? {
        return Err("zero-limit boundary".into());
    }
    c.ranked_searches += 1;
    boundary_checks += 1;
    if state.range(epoch, cut, (1, 13), (500, 501))?
        != oracle.range(epoch, cut, (1, 13), (500, 501))?
    {
        return Err("empty-window boundary".into());
    }
    c.range_reads += 1;
    boundary_checks += 1;
    c.replacement_checks += boundary_checks;
    let mut late_position = Value::Null;
    if index >= 6 {
        let late = oracle
            .positions
            .iter()
            .find(|r| r.id == 1019)
            .ok_or("late event missing")?;
        if !state.policy.refuses_key(late.puts[0].key) {
            let late_row = oracle
                .range(epoch, cut, (1, 13), (0, 120))?
                .into_iter()
                .find(|r| r.position == late.position)
                .ok_or("late event not in old range")?;
            if late_row.time != 5 {
                return Err("late event time".into());
            }
        } else if late.at != 5 {
            return Err("late event record".into());
        }
        late_position = json!(late.position);
    }
    c.replacement_checks += points + range_rows + search_hits;
    Ok(json!({
        "points": points,
        "range_reads": fixture::range_windows(index).len(),
        "range_rows": range_rows,
        "searches": fixture::search_terms(index).len(),
        "search_hits": search_hits,
        "boundary_checks": boundary_checks,
        "late_position": late_position,
    }))
}

pub(super) fn fork_checks(
    state: &model::State,
    oracle: &oracle::Snapshot,
    fork: &Option<ForkState>,
    c: &mut Counters,
) -> Result<Value, String> {
    let Some(fork) = fork else {
        return Ok(json!({"pin": null}));
    };
    if state.receipts.keys().any(|id| *id >= fixture::PRIVATE_BASE) {
        return Err("private fork leaked into main receipts".into());
    }
    let child = state.child(fork.pin, &fork.intents)?;
    let cold = oracle.child(fork.pin, &fork.intents)?;
    if child.commitment() != cold.commitment() {
        return Err("fork commitment".into());
    }
    let epoch = child.policy.epoch;
    let cut = child.through;
    let private_key = fork
        .intents
        .last()
        .and_then(|intent| intent.puts.first())
        .map(|put| put.key)
        .ok_or("fork has no private write")?;
    if child.point(epoch, cut, private_key)? != cold.point(epoch, cut, private_key)? {
        return Err("fork point".into());
    }
    if child.range(epoch, cut, (500, 600), (0, 2000))?
        != cold.range(epoch, cut, (500, 600), (0, 2000))?
    {
        return Err("fork range".into());
    }
    if child.search(epoch, cut, &["private"], 5)? != cold.search(epoch, cut, &["private"], 5)? {
        return Err("fork search".into());
    }
    c.fork_intents += fork.intents.len() as u32;
    Ok(json!({
        "pin": fork.pin,
        "intents": fork.intents.len(),
        "commitment": child.commitment(),
    }))
}
