use super::*;
use history::{History, Run};
use qoredb_goals::canonical::digest_of;
mod cut;
pub(super) mod vote;
pub(super) mod waves;

pub(super) struct Wire {
    pub total: u64,
    pub order: u64,
    pub selection: u64,
    pub residual_ns: u64,
    pub overlap_ns: u64,
    pub vote: Option<vote::Cost>,
}

struct Pair {
    member: usize,
    call: Value,
    reply: Value,
    start: u64,
    end: u64,
    bytes: u64,
    vote: Option<order::VoteTimes>,
    probing: Option<Value>,
    cut: Option<Value>,
}

fn parse(e: &Exchange, config: &Value) -> Result<Pair> {
    parse_wire(e, config, false, false)
}

fn parse_wire(e: &Exchange, config: &Value, slices: bool, grant: bool) -> Result<Pair> {
    let request: Value = serde_json::from_str(&e.request)?;
    let member = usize::try_from(number(&request, "member")?).map_err(|_| bad("member"))?;
    let call = &request["call"];
    require(
        member < 3
            && request == json!({"config":config,"member":member,"term":2,"call":call})
            && serde_json::to_vec(&request)?.len() == e.request.len(),
        "invalid packet envelope",
    )?;
    let mut bytes = e.request.len() as u64 + 4;
    let reply = match (&e.response, member) {
        (None, 2)
            if call == "Inspect"
                || ["Ballot", "Precheck", "Recheck", "Offer", "StageWaves"]
                    .iter()
                    .any(|name| call.get(*name).is_some())
                || (slices && call.get("Slices").is_some())
                || (grant && call.get("Grant").is_some()) =>
        {
            Value::Null
        }
        (Some(raw), 0 | 1) => {
            let reply: Value = serde_json::from_str(raw)?;
            let value = &reply["value"]["Ok"];
            require(
                !value.is_null()
                    && reply
                        == json!({"member":member,"config":config,"term":2,"value":{"Ok":value}})
                    && serde_json::to_vec(&reply)?.len() == raw.len(),
                "invalid peer response",
            )?;
            bytes += raw.len() as u64 + 4;
            value.clone()
        }
        _ => return Err(bad("missing voter or response from withheld member")),
    };
    Ok(Pair {
        member,
        call: call.clone(),
        reply,
        start: e.start_ns,
        end: e.finish_ns,
        bytes,
        vote: e.vote,
        probing: e.probing.clone(),
        cut: e.cut.clone(),
    })
}

fn status(p: &Pair, config: &Value, head: &Value, volumes: &mut [Option<Value>; 2]) -> Result<()> {
    require(p.call == "Inspect", "missing quorum inspection")?;
    if p.member == 2 {
        return Ok(());
    }
    let m = p.member;
    let owners = &p.reply["Status"][0]["volumes"];
    let [a, b]: [[u8; 16]; 2] = serde_json::from_value(owners.clone())?;
    require(
        a != b
            && volumes[m].get_or_insert_with(|| owners.clone()) == owners
            && p.reply
                == json!({"Status":[{"config":config,"member":m,"term":2,"head":head,"accepted":null,"volumes":owners},0]}),
        "changed membership, tentative vote or stale head",
    )
}

fn deposits(
    ops: &[Pair],
    config: &Value,
    h: &History,
    volumes: &mut [Option<Value>; 2],
) -> Result<u64> {
    require(ops.len() == 10, "incomplete parallel deposits")?;
    let mut surveys = [vec![], vec![], vec![]];
    let mut first = [u64::MAX; 2];
    let mut last = [0u64; 2];
    let mut seen = [[false; 2]; 2];
    for op in ops {
        if op.call == "Inspect" {
            status(op, config, &h.initial, volumes)?;
            surveys[op.member].push(op.end);
            continue;
        }
        let k = (0..2)
            .find(|i| {
                let at = i * 4;
                op.call == json!({"DepositInputs":[h.initial,&h.target.inputs[at..at+4]]})
            })
            .ok_or_else(|| bad("different private inputs"))?;
        let key = digest_of(&&h.target.keys[4 * k..4 * k + 4])?;
        require(
            !seen[op.member][k] && op.reply == json!({"Deposited":key}),
            "inconsistent private receipt",
        )?;
        seen[op.member][k] = true;
        first[k] = first[k].min(op.start);
        last[k] = last[k].max(op.end);
    }
    require(seen == [[true; 2]; 2], "incomplete deposit quorum")?;
    for group in &mut surveys {
        group.sort_unstable();
        require(
            group.len() == 2
                && group[0] <= first[0].min(first[1])
                && group[1] <= first[0].max(first[1]),
            "late deposit inspection",
        )?;
    }
    Ok(last[0].min(last[1]).saturating_sub(first[0].max(first[1])))
}

fn round(ops: &[Pair], n: usize, after: u64) -> Result<u64> {
    require(
        ops.len() == n
            && (0..n).all(|i| ops.iter().any(|p| p.member == i))
            && ops.iter().all(|p| p.start >= after),
        "duplicate voter, overlap or missing round",
    )?;
    Ok(ops.iter().map(|p| p.end).max().expect("nonempty round"))
}

fn prepare(ops: &[Pair], run: &Run, after: u64, selected: u64) -> Result<String> {
    let end = round(ops, 2, after)?;
    require(end <= selected, "preparation crossed selection")?;
    let key = ops[0].reply["Ready"][0]
        .as_str()
        .filter(|s| is_sha256(s))
        .ok_or_else(|| bad("missing draft identity"))?;
    for p in ops {
        let r = &p.reply["Ready"][1];
        let owners: [u64; 2] = serde_json::from_value(r["owners"].clone())?;
        let work = number(r, "build_us")?
            .checked_add(number(r, "stage_us")?)
            .ok_or_else(|| bad("invalid preparation time"))?;
        require(
            p.call == json!({"Prepare":[run.parent,"Log",run.commands]})
                && p.reply == json!({"Ready":[key,r]})
                && r["member"] == p.member
                && r["image"] == 0
                && r["verified"] == 8
                && number(r, "commands")? == ledger::prepared_bytes(run)?
                && r.as_object().is_some_and(|row| row.len() == 7)
                && !owners.contains(&0)
                && work <= (p.end - p.start) / 1000,
            "different Log preparation",
        )?;
    }
    Ok(key.into())
}

struct Control<'a> {
    config: &'a Value,
    volumes: &'a mut [Option<Value>; 2],
}

impl Control<'_> {
    fn publication(&mut self, ops: &[Pair], run: &Run, arm: Arm, selected: u64) -> Result<u64> {
        let log = arm == Arm::Log;
        let rival = run.inputs.len() == 1;
        require(
            ops.len() == if log { 10 } else { 8 },
            "wrong publication packet count",
        )?;
        let ready = round(&ops[..3], 3, 0)?;
        for p in &ops[..3] {
            status(p, self.config, &run.parent, self.volumes)?;
        }
        let planner = &ops[3];
        let planned = round(&ops[3..4], 1, ready)?;
        let request = if rival {
            json!({"Plan":[run.parent,"Ordered",run.inputs]})
        } else if arm.staged() {
            json!({"BindInputs":[run.parent,run.keys]})
        } else {
            json!({"Window":[run.parent,run.inputs]})
        };
        let answer = if arm.staged() {
            json!({"Bound":[run.plan,run.tip]})
        } else {
            json!({"Planned":run.plan})
        };
        require(
            planner.call == request && planner.reply == answer,
            "changed transcript, validation or head",
        )?;
        let (vote, learn, after) = if log {
            let id = prepare(&ops[4..6], run, planned, selected)?;
            (
                json!({"Select":id}),
                json!({"Activate":[id,[0,1]]}),
                selected,
            )
        } else {
            let vote = if arm.staged() {
                json!({"VoteInputs":[run.parent,run.tip,run.claims]})
            } else {
                json!({"StageRun":[run.parent,run.commands]})
            };
            (vote, json!({"LearnRun":[run.tip,[0,1]]}), planned)
        };
        let accept = &ops[ops.len() - 4..ops.len() - 2];
        let apply = &ops[ops.len() - 2..];
        let chosen = round(accept, 2, after)?;
        let closed = round(apply, 2, chosen)?;
        for p in accept {
            require(
                p.call == vote && p.reply == json!({"Voted":run.tip}),
                "mismatched vote",
            )?;
        }
        for p in apply {
            require(
                p.call == learn && p.reply == json!({"Closed":[run.tip,run.receipts]}),
                "mismatched applied receipts",
            )?;
        }
        Ok((chosen - accept[0].start) + (closed - apply[0].start))
    }
}

pub(super) fn verify(
    trace: &[Exchange],
    sample: &Sample,
    config: &Value,
    history: &History,
    volumes: &mut [Option<Value>; 2],
) -> Result<Wire> {
    let mut ops = Vec::new();
    let mut last = sample.start_ns;
    let mut total = 0;
    let mut order = 0;
    let mut selection = 0;
    for e in trace {
        let p = parse(e, config)?;
        require(
            last <= p.start && p.start <= p.end && p.end <= sample.ack_ns,
            "unbounded packet timing",
        )?;
        last = p.start;
        total += p.bytes;
        if p.start >= sample.ordering_ns {
            order += p.bytes;
        }
        if p.start >= sample.selecting_ns {
            selection += p.bytes;
        }
        ops.push(p);
    }
    let split = ops.partition_point(|p| p.start < sample.deposited_ns);
    let bind = ops.partition_point(|p| p.start < sample.ordering_ns);
    require(
        ops[..split].iter().all(|p| p.end <= sample.deposited_ns)
            && ops[split..bind].iter().all(|p| p.end <= sample.ordering_ns),
        "phase ended before its replies",
    )?;
    if history.changes.is_none() {
        require(
            ops.iter().all(|p| p.probing.is_none()),
            "unexpected physical probe evidence",
        )?;
    }
    if history.measured_cut {
        cut::verify_frames(&ops[..split], &ops[split..bind], &ops[bind..], sample)?;
    } else {
        require(
            ops.iter().all(|p| p.cut.is_none()),
            "unexpected frame witness",
        )?;
    }
    let overlap_ns = if sample.case.arm.linked() {
        cut::offer(&ops[..split], history, sample, config, volumes)?;
        0
    } else if sample.case.arm.precheck() {
        vote::precheck(&ops[..split], history, sample)?;
        0
    } else if sample.case.arm.staged() {
        deposits(&ops[..split], config, history, volumes)?
    } else {
        require(split == 0, "unexpected deposit")?;
        0
    };
    let mut control = Control { config, volumes };
    if history.lagging.is_some() {
        let charged = vote::check(
            &mut control,
            &ops[split..bind],
            &ops[bind..],
            history,
            sample,
        )?;
        return Ok(Wire {
            total,
            order,
            selection,
            residual_ns: 0,
            overlap_ns,
            vote: Some(charged),
        });
    }
    require(
        ops.iter().all(|p| p.vote.is_none()),
        "unexpected vote evidence",
    )?;
    if let Some(rival) = &history.rival {
        control.publication(&ops[split..bind], rival, Arm::Direct, 0)?;
    } else {
        require(bind == split, "unexpected intervening writer")?;
    }
    let removed = control.publication(
        &ops[bind..],
        &history.target,
        sample.case.arm,
        sample.selecting_ns,
    )?;
    let residual_ns = (sample.ack_ns - sample.ordering_ns)
        .checked_sub(removed)
        .ok_or_else(|| bad("overlapping rounds"))?;
    Ok(Wire {
        total,
        order,
        selection,
        residual_ns,
        overlap_ns,
        vote: None,
    })
}
