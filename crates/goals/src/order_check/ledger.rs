//! Price serialized ledger requests, not compressed frame sizes or storage blocks.
use super::*;
use history::{History, Run};

pub(super) fn put(key: &str, payload: &Value) -> Result<Value> {
    Ok(
        json!({"entity":key,"event_time":null,"operation":{"kind":"put","payload":serde_json::to_string(payload)?}}),
    )
}

pub(super) fn charge(id: &str, mutations: &[Value]) -> Result<u64> {
    Ok(serde_json::to_vec(&json!({"request_id":id,"mutations":mutations}))?.len() as u64)
}

pub(super) fn ballots(run: &Run, arm: Arm) -> Result<Vec<Value>> {
    let mut prior = &run.parent;
    let mut rows = Vec::new();
    for (i, head) in run.heads.iter().enumerate() {
        let stored = if arm.reference() {
            json!({"staged":{"key":run.keys[i],"verdict":run.claims[i].1,"batch":qoredb_goals::canonical::digest_of(&run.keys)?}})
        } else if arm.staged() {
            json!({"staged":{"key":run.keys[i],"verdict":run.claims[i].1}})
        } else {
            json!({"complete":{"prior":prior,"command":run.commands[i]}})
        };
        rows.push(put(
            &format!("vote/{}", head["digest"].as_str().expect("generated head")),
            &stored,
        )?);
        prior = head;
    }
    Ok(rows)
}

pub(super) fn prepared_bytes(run: &Run) -> Result<u64> {
    charge(
        &format!("prepare/{}", "0".repeat(64)),
        &ballots(run, Arm::Direct)?,
    )
}

fn group(run: &Run, arm: Arm, mut status: Value, sequence: u64) -> Result<u64> {
    let (last, previous) = run.heads.split_last().ok_or_else(|| bad("empty order"))?;
    status["head"] = run.parent.clone();
    status["accepted"] = json!({"term":2,"next":last,"prefix":previous});
    let mut vote = if arm == Arm::Log {
        vec![]
    } else {
        ballots(run, arm)?
    };
    vote.push(put("quorum/v1", &status)?);
    let mut seal = Vec::new();
    for head in &run.heads {
        seal.push(put(
            &format!("slot/{}", head["slot"]),
            &json!({"next":head,"votes":[0,1]}),
        )?);
    }
    status["head"] = last.clone();
    status["accepted"] = Value::Null;
    seal.push(put("quorum/v1", &status)?);
    Ok(charge(&format!("write/{sequence}"), &vote)?
        + charge(&format!("write/{}", sequence + 1), &seal)?)
}

pub(super) fn check(
    sample: &Sample,
    config: &Value,
    volumes: &[Option<Value>; 2],
    h: &History,
) -> Result<()> {
    let mut total = 0;
    let mut seq = 4;
    let target = &h.target;
    let arm = sample.case.arm;
    if arm.reference() {
        let batch = qoredb_goals::canonical::digest_of(&target.keys)?;
        let rows = target
            .keys
            .iter()
            .zip(&target.inputs)
            .map(|(key, input)| put(&format!("input/{batch}/{key}"), input))
            .collect::<Result<Vec<_>>>()?;
        total += charge(&format!("cut/{batch}"), &rows)?;
        seq += 1;
    }
    if arm.staged() {
        for part in [0, 4] {
            let mut rows = Vec::new();
            for i in part..part + 4 {
                rows.push(put(
                    &format!("input/{}", target.keys[i]),
                    &target.inputs[i],
                )?);
            }
            total += charge(&format!("deposit/{}", "0".repeat(64)), &rows)?;
            seq += 1;
        }
    }
    let status =
        |member: usize| json!({"member":member,"term":2,"config":config,"volumes":volumes[member]});
    let mut costs = [total; 2];
    if let Some(rival) = &h.rival {
        for (i, bytes) in costs.iter_mut().enumerate() {
            *bytes += group(rival, Arm::Direct, status(i), seq)?;
        }
        seq += 2;
    }
    if arm == Arm::Log {
        let prep = prepared_bytes(target)?;
        for value in &mut costs {
            *value += prep;
        }
        seq += 1;
    }
    for (i, bytes) in costs.into_iter().enumerate() {
        require(
            bytes + group(target, arm, status(i), seq)? == sample.voters[i].ledger_bytes,
            "ledger request charge differs from reconstructed mutations",
        )?;
    }
    Ok(())
}
