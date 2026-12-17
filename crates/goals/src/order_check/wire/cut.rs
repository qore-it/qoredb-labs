//! Check the offer, the one-shot proof charges and the resolving control.
use super::*;
#[cfg(test)]
mod tests;

pub(super) fn offer(
    ops: &[Pair],
    h: &History,
    s: &Sample,
    config: &Value,
    volumes: &mut [Option<Value>; 2],
) -> Result<()> {
    let id = h
        .offer
        .as_ref()
        .ok_or_else(|| bad("missing content identity"))?;
    let changes = h
        .changes
        .as_ref()
        .ok_or_else(|| bad("missing initial observations"))?;
    round(ops, 3, s.start_ns)?;
    let request = json!({"Offer":[h.initial,s.case.arm,h.target.inputs]});
    for p in ops {
        require(
            p.vote.is_none() && p.call == request,
            "offer changed inputs or cast a vote",
        )?;
        vote::incremental::physical(p, changes.unique, Value::Null)?;
        if p.member == 2 {
            require(p.reply.is_null(), "withheld offer")?;
            continue;
        }
        let owners = &p.reply["Offered"][0]["volumes"];
        let [a, b]: [[u8; 16]; 2] = serde_json::from_value(owners.clone())?;
        let expected = json!({"config":config,"member":p.member,"term":2,"head":h.initial,
            "accepted":null,"volumes":owners});
        require(
            a != b
                && volumes[p.member].get_or_insert_with(|| owners.clone()) == owners
                && p.reply == json!({"Offered":[expected,id,h.target.plan["work"]]}),
            "offer not bound to its voter, inputs and term",
        )?;
    }
    Ok(())
}

pub(super) fn work(
    p: &Pair,
    resolved: u64,
    bound_bytes: u64,
    checked_frames: u64,
    checked_bytes: u64,
) -> Result<()> {
    let expected = (p.member < 2).then(|| {
        json!({
            "resolved":resolved,"bound_bytes":bound_bytes,"checked_frames":checked_frames,
            "checked_bytes":checked_bytes,
        })
    });
    require(
        p.cut == expected,
        "wrong command resolution, frame binding or rehash charge",
    )
}

pub(super) fn verify_frames(
    pre: &[Pair],
    rival: &[Pair],
    order: &[Pair],
    s: &Sample,
) -> Result<()> {
    let arm = s.case.arm;
    let sealed = arm.sealed();
    let reference = u64::from(arm.reference());
    let votes = if arm.linked() { 2 } else { 3 };
    require(order.len() == votes + 2, "wrong activation width")?;
    for p in pre {
        let [deposit, _, _] = growth(s, p.member)?;
        work(p, 0, deposit, reference, deposit)?;
    }
    for p in rival {
        work(p, u64::from(p.call.get("LearnRun").is_some()), 0, 0, 0)?;
    }
    for p in &order[..votes] {
        let [deposit, _, vote] = growth(s, p.member)?;
        work(p, 0, if sealed { vote } else { 0 }, reference, deposit)?;
    }
    for p in &order[votes..] {
        let [deposit, _, vote] = growth(s, p.member)?;
        if sealed {
            work(
                p,
                0,
                0,
                1 + reference,
                deposit
                    .checked_add(vote)
                    .ok_or_else(|| bad("frame overflow"))?,
            )?;
        } else {
            work(p, 8, 0, 0, 0)?;
        }
    }
    Ok(())
}

fn growth(s: &Sample, member: usize) -> Result<[u64; 3]> {
    if member == 2 {
        return Ok([0; 3]);
    }
    s.voters
        .get(member)
        .and_then(|m| m.frame_growth)
        .ok_or_else(|| bad("no frame growth"))
}

pub(super) fn summary(rows: &[(&Sample, &Wire)]) -> Result<Value> {
    let mut charges = Vec::new();
    for (s, _) in rows {
        let mut amounts = [0; 4];
        for (id, voter) in s.voters.iter().enumerate() {
            let [offer, rival, vote] = growth(s, id)?;
            amounts[0] += offer;
            amounts[1] += rival;
            amounts[2] += vote;
            amounts[3] += voter.ledger_growth - offer - rival - vote;
        }
        charges.push(amounts);
    }
    require(
        !charges.is_empty() && charges.iter().all(|row| *row == charges[0]),
        "frame sizes changed across identical histories",
    )?;
    let [offer, rival, vote, flush] = charges[0];
    let arm = rows[0].0.case.arm;
    let checked = if arm.sealed() { offer + vote } else { 0 };
    Ok(json!({
        "offer_bytes":offer,"rival_bytes":rival,"acceptance_bytes":vote,"flush_bytes":flush,
        "bound_bytes":offer+if arm.sealed(){vote}else{0},
        "witness_check_bytes":2*offer+checked,
        "activation_check_bytes":checked,
        "activation_checks":if arm.sealed(){2+2*u64::from(arm.reference())}else{0},
        "activation_resolutions":if arm.sealed(){0}else{16}
    }))
}
