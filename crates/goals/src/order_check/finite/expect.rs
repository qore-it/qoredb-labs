//! Recompute the scalar history, recovered records and protocol calls.
use super::*;
use qoredb_goals::convergence::finite::evidence::Document;
use std::collections::BTreeSet;

pub(super) const LIMIT: u64 = 120_000_000_000;

pub(super) struct CalledHop {
    pub kind: &'static str,
    pub call: Value,
    pub answer: Option<Value>,
}

fn add(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b).ok_or_else(|| bad("file count overflow"))
}

pub(super) fn shape_name(shape: order::wave::Shape) -> &'static str {
    match shape {
        order::wave::Shape::Open => "Open",
        order::wave::Shape::Guarded => "Guarded",
        order::wave::Shape::Reply => "Reply",
        order::wave::Shape::Abandon => "Abandon",
    }
}

pub(super) fn window_count(shape: order::wave::Shape) -> usize {
    if shape == order::wave::Shape::Abandon {
        1
    } else {
        3
    }
}

pub(super) fn total_windows() -> usize {
    order::wave::SHAPES
        .into_iter()
        .map(window_count)
        .sum::<usize>()
}

pub(super) fn config(domain: [u8; 16]) -> Value {
    json!({
        "domain":domain,"generation":1,"design":"Complete","placement":[10,20,30]
    })
}

pub(super) fn gap_counts() -> (u64, u64) {
    let mut total = 0u64;
    let mut restored = 0u64;
    for shape in order::wave::SHAPES {
        let count = window_count(shape);
        let end = count * order::wave::WIDTH;
        for mask in 1u8..(1u8 << count) {
            for _loss in 0..3 {
                for pending in [0usize, 1, 8] {
                    let positions = (0..end)
                        .filter(|position| {
                            mask & (1 << (position / order::wave::WIDTH)) != 0
                                || *position >= end - pending
                        })
                        .count();
                    total += 1;
                    restored += u64::from(positions <= order::wave::WIDTH);
                }
            }
        }
    }
    (restored, total - restored)
}

pub(super) fn expected_physical_files() -> Result<u64> {
    let samples = order::file::schedule().len() as u64;
    let donors = order::wave::SHAPES.len() as u64;
    let (restored, refused) = gap_counts();
    let incidents = add(restored, refused)?;
    add(
        add(
            donors,
            samples
                .checked_mul(2)
                .ok_or_else(|| bad("file count overflow"))?,
        )?,
        incidents
            .checked_mul(2)
            .ok_or_else(|| bad("file count overflow"))?,
    )
}

pub(super) fn best_cut<'a, I>(rounds: I) -> Result<u64>
where
    I: IntoIterator<Item = &'a order::file::Round>,
{
    let mut best: Option<u64> = None;
    for round in rounds {
        let mut widest = 0u64;
        for stamp in &round.cut {
            let span = stamp
                .finish_ns
                .checked_sub(stamp.start_ns)
                .ok_or_else(|| bad("timing interval reversed"))?;
            require(span > 0, "empty cut interval")?;
            widest = widest.max(span);
        }
        best = Some(best.map_or(widest, |value| value.min(widest)));
    }
    let best = best.ok_or_else(|| bad("missing device baseline"))?;
    require((1..=LIMIT).contains(&best), "invalid device baseline")?;
    Ok(best)
}

pub(super) fn local_best(report: &order::file::Report) -> Result<u64> {
    best_cut(report.samples.iter().flat_map(|s| &s.timing.rounds))
}

pub(super) fn probes_from_inputs(inputs: &[Value]) -> Result<u64> {
    let mut probes = BTreeSet::new();
    for input in inputs {
        let reads = input["reads"]
            .as_array()
            .ok_or_else(|| bad("missing input reads"))?;
        for read in reads {
            let key = u8::try_from(number(read, "key")?).map_err(|_| bad("invalid read key"))?;
            let effective = read["select"].get("Effective").and_then(Value::as_i64);
            probes.insert((key, effective));
        }
        let unique = input["unique"]
            .as_array()
            .ok_or_else(|| bad("missing unique reads"))?;
        for key in unique {
            let key = u8::try_from(key.as_u64().ok_or_else(|| bad("invalid unique key"))?)
                .map_err(|_| bad("invalid unique key"))?;
            probes.insert((key, None));
        }
    }
    Ok(probes.len() as u64)
}

pub(super) fn committed_count(run: &history::Run) -> Result<u64> {
    require(
        run.claims.len() == run.inputs.len(),
        "missing input verdict",
    )?;
    let outcomes = run.plan["outcomes"]
        .as_array()
        .ok_or_else(|| bad("missing outcome plan"))?;
    require(outcomes.len() == run.inputs.len(), "outcome count changed")?;
    let mut committed = 0u64;
    for (index, (_, verdict)) in run.claims.iter().enumerate() {
        let recorded = outcomes[index]["verdict"]
            .as_str()
            .ok_or_else(|| bad("missing recorded verdict"))?;
        require(*verdict == recorded, "claim and outcome disagree")?;
        committed += u64::from(*verdict == "Committed");
    }
    Ok(committed)
}

pub(super) fn documents(run: &history::Run, window: usize) -> Result<(Vec<Document>, u64)> {
    require(
        run.claims.len() == run.inputs.len(),
        "missing input verdict",
    )?;
    let mut documents = Vec::new();
    let mut total = 0u64;
    for (input_index, (input, (_, verdict))) in run.inputs.iter().zip(&run.claims).enumerate() {
        if *verdict != "Committed" {
            continue;
        }
        let writes = input["writes"]
            .as_array()
            .ok_or_else(|| bad("missing committed writes"))?;
        let position = window
            .checked_mul(order::wave::WIDTH)
            .and_then(|base| base.checked_add(input_index))
            .and_then(|base| base.checked_add(1))
            .ok_or_else(|| bad("position overflow"))? as u64;
        for (ordinal, write) in writes.iter().enumerate() {
            let key =
                u8::try_from(number(write, "key")?).map_err(|_| bad("invalid document key"))?;
            let edit = write["edit"]
                .as_object()
                .ok_or_else(|| bad("non-scalar committed document"))?;
            require(edit.len() == 1, "non-scalar committed document")?;
            let text = edit
                .get("Put")
                .and_then(Value::as_str)
                .ok_or_else(|| bad("non-scalar committed document"))?;
            require(!text.is_empty(), "empty document text")?;
            total = total
                .checked_add(text.len() as u64)
                .ok_or_else(|| bad("document text overflow"))?;
            documents.push(Document {
                key,
                position,
                ordinal,
                text: text.to_owned(),
            });
        }
    }
    Ok((documents, total))
}

fn pre_kinds(shape: order::wave::Shape, ordinal: usize) -> Vec<&'static str> {
    if shape == order::wave::Shape::Reply && ordinal > 0 {
        let mut kinds = vec!["View", "Observe"];
        kinds.extend(["View"; order::wave::WIDTH - 1]);
        kinds
    } else {
        Vec::new()
    }
}

fn matches_kind(kind: &str, call: &Value) -> bool {
    match kind {
        "View" => call
            .get("Read")
            .and_then(Value::as_array)
            .and_then(|read| read.get(2))
            .is_some_and(|view| view.get("View").is_some()),
        "Follow" => call
            .get("Read")
            .and_then(Value::as_array)
            .and_then(|read| read.get(2))
            .is_some_and(|follow| follow.get("Follow").is_some()),
        "Observe" => call.get("Observe").is_some(),
        _ => false,
    }
}

pub(super) fn pre_calls(
    shape: order::wave::Shape,
    expected: &history::waves::Expected,
    ordinal: usize,
) -> Result<Vec<CalledHop>> {
    let kinds = pre_kinds(shape, ordinal);
    let calls = expected
        .calls
        .get(ordinal)
        .ok_or_else(|| bad("missing read calls"))?;
    require(calls.len() == kinds.len(), "wrong read call count")?;
    if !calls.is_empty() {
        require(
            calls[2..].windows(2).all(|pair| pair[0] == pair[1]),
            "coalesced views differ in request or answer",
        )?;
    }
    let mut result = Vec::with_capacity(kinds.len());
    for (kind, (call, answer)) in kinds.into_iter().zip(calls) {
        require(matches_kind(kind, call), "read call kind changed")?;
        result.push(CalledHop {
            kind,
            call: call.clone(),
            answer: Some(answer.clone()),
        });
    }
    Ok(result)
}

pub(super) fn post_calls(
    expected: &history::waves::Expected,
    ordinal: usize,
) -> Result<Vec<CalledHop>> {
    let run = expected
        .runs
        .get(ordinal)
        .ok_or_else(|| bad("missing expected run"))?;
    let token = expected
        .offers
        .get(ordinal)
        .ok_or_else(|| bad("missing expected offer"))?;
    let lower = expected
        .pins
        .get(ordinal * order::wave::WIDTH)
        .ok_or_else(|| bad("missing lower view pin"))?;
    let upper = expected
        .pins
        .get((ordinal + 1) * order::wave::WIDTH)
        .ok_or_else(|| bad("missing upper view pin"))?;
    let view_lower = json!({"branch":0,"cut":lower,"policy":0});
    let view_upper = json!({"branch":0,"cut":upper,"policy":0});
    let pages = expected
        .pages
        .get(ordinal)
        .ok_or_else(|| bad("missing expected feed"))?;
    let page = json!({"view":&view_upper,"query":null,"items":pages,"next":null});
    Ok(vec![
        CalledHop {
            kind: "Offer",
            call: json!({"Offer":[&run.parent,"InlineSeal",&run.inputs]}),
            answer: None,
        },
        CalledHop {
            kind: "Publish",
            call: json!({"Publish":[&run.parent,token.as_str()]}),
            answer: None,
        },
        CalledHop {
            kind: "LearnRun",
            call: json!({"LearnRun":[&run.tip,[0,1]]}),
            answer: None,
        },
        CalledHop {
            kind: "View",
            call: json!({"Read":[&run.tip,0,{"View":[0,null]}]}),
            answer: Some(json!({"Answer":{"View":&view_upper}})),
        },
        CalledHop {
            kind: "Follow",
            call: json!({"Read":[&run.tip,0,{"Follow":[&view_lower,&view_upper,order::wave::WIDTH]}]}),
            answer: Some(json!({"Answer":{"Feed":page}})),
        },
    ])
}
