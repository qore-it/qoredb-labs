//! Preserve both the per-voter critical path and all work concurrent with the ledger.
use super::*;
use order::VoteTimes;
pub(super) mod incremental;
pub(super) use incremental::precheck;

#[derive(Default)]
pub(in crate::order_check) struct Cost {
    calls: u64,
    inspect: u64,
    planner: u64,
    before: u64,
    validation: u64,
    predecessor: u64,
    prewrite: u64,
    ledger: u64,
    building: u64,
    overlap: u64,
    joint_drafts: u64,
    vote: u64,
    confirm: u64,
    pub(in crate::order_check) apply: u64,
    exit: u64,
    without_ledger: u64,
    kernel: u64,
    probes: Option<incremental::Bill>,
}

fn span([a, b]: [u64; 2]) -> u64 {
    b - a
}

fn intersect([a, b]: [u64; 2], [c, d]: [u64; 2]) -> u64 {
    b.min(d).saturating_sub(a.max(c))
}

pub(super) fn check_clock(p: &Pair, draft: bool) -> Result<VoteTimes> {
    let t = p.vote.ok_or_else(|| bad("missing validation timing"))?;
    let [start, validated] = t.validation;
    let [write, durable] = t.ledger;
    require(
        p.start <= start
            && start < validated
            && validated <= t.prepared
            && t.prepared <= write
            && write < durable
            && durable <= p.end
            && t.draft.is_some() == draft
            && t.draft
                .is_none_or(|[begin, end]| t.prepared <= begin && begin < end && end <= p.end),
        "inconsistent validation, draft or durable interval",
    )?;
    Ok(t)
}

fn prices(ops: &[Pair], sample: &Sample, n: usize) -> Result<Cost> {
    let mut cost = Cost {
        calls: ops.len() as u64,
        ..Cost::default()
    };
    let first = ops.len() - 2 - n;
    let accepted = &ops[first..first + n];
    let apply = &ops[first + n..];
    let start = accepted[0].start;
    let end = round(accepted, n, sample.ordering_ns)?;
    let done = round(apply, 2, end)?;
    cost.before = start - sample.ordering_ns;
    if first != 0 {
        cost.inspect = round(&ops[..3], 3, sample.ordering_ns)? - sample.ordering_ns;
        cost.planner = ops[3].end - ops[3].start;
    }
    cost.vote = end - start;
    cost.confirm = apply[0].start - end;
    cost.apply = done - apply[0].start;
    cost.exit = sample.ack_ns - done;
    let mut adjusted = start;
    for p in accepted {
        if p.member == 2 {
            require(p.vote.is_none(), "absent vote received timing credit")?;
            adjusted = adjusted.max(p.end);
            continue;
        }
        let t = check_clock(p, sample.case.arm.draft())?;
        let private = t.draft.map_or(0, span);
        let overlap = t.draft.map_or(0, |a| intersect(a, t.ledger));
        let prewrite = t.prepared - t.validation[0];
        cost.validation = cost.validation.max(span(t.validation));
        cost.predecessor = cost.predecessor.max(t.prepared - t.validation[1]);
        cost.prewrite = cost.prewrite.max(prewrite);
        cost.ledger = cost.ledger.max(span(t.ledger));
        cost.building = cost.building.max(private);
        cost.kernel = cost.kernel.max(prewrite + private);
        cost.overlap += overlap;
        cost.joint_drafts += u64::from(overlap > 0);
        // Do not subtract the draft twice or add parallel voter durations.
        adjusted = adjusted.max(p.end - (span(t.ledger) - overlap));
    }
    cost.without_ledger = sample.ack_ns - sample.ordering_ns - (end - adjusted);
    require(
        cost.without_ledger >= cost.kernel
            && cost.before + cost.vote + cost.confirm + cost.apply + cost.exit
                == sample.ack_ns - sample.ordering_ns,
        "incomplete vote critical path",
    )?;
    Ok(cost)
}

fn interaction(control: &mut Control<'_>, ops: &[Pair], rival: &Run, h: &History) -> Result<()> {
    require(
        ops.len() == if h.changes.is_some() { 8 } else { 12 },
        "missing rival or delayed observation",
    )?;
    control.publication(&ops[..8], rival, Arm::Direct, 0)?;
    for (index, p) in ops.iter().enumerate() {
        if matches!(index, 4 | 5) {
            check_clock(p, false)?;
        } else {
            require(p.vote.is_none(), "unexpected timing outside acceptance")?;
        }
    }
    if h.changes.is_some() {
        for p in ops {
            incremental::physical(p, 0, Value::Null)?;
        }
        return Ok(());
    }
    let after = ops[6].end.max(ops[7].end);
    let ready = round(&ops[8..11], 3, after)?;
    for p in &ops[8..11] {
        status(p, control.config, &rival.tip, control.volumes)?;
    }
    let input = &h.target.inputs[3]["base"];
    let read = &ops[11];
    require(
        read.start >= ready
            && read.member == 0
            && read.call == json!({"Observe":[rival.tip,0,input,42,"Latest"]})
            && read.reply
                == json!({"Answer":{"Point":{"view":input,"key":42,"select":"Latest","document":null}}}),
        "delayed client changed cut or read",
    )?;
    Ok(())
}

pub(super) fn check(
    control: &mut Control<'_>,
    gap: &[Pair],
    ops: &[Pair],
    h: &History,
    s: &Sample,
) -> Result<Cost> {
    if let Some(rival) = &h.rival {
        interaction(control, gap, rival, h)?;
    } else {
        require(gap.is_empty(), "unexpected rival")?;
    }
    let arm = s.case.arm;
    let r = &h.target;
    let joint = arm.ballot();
    require(
        ops.len()
            == if arm.linked() {
                4
            } else if joint {
                5
            } else {
                8
            },
        "wrong number of vote exchanges",
    )?;
    let (first, n, call, answer) = if arm.linked() {
        let id = h.offer.as_ref().ok_or_else(|| bad("missing offer"))?;
        (
            0,
            2,
            json!({"Publish":[r.parent,id]}),
            json!({"Certified":[r.tip,r.plan]}),
        )
    } else if joint {
        (
            0,
            3,
            if arm.recheck() {
                json!({"Recheck":[r.parent,r.inputs,arm]})
            } else {
                json!({"Ballot":[r.parent,r.inputs,arm.draft()]})
            },
            json!({"Certified":[r.tip,r.plan]}),
        )
    } else {
        let ready = round(&ops[..3], 3, s.ordering_ns)?;
        for p in &ops[..3] {
            status(p, control.config, &r.parent, control.volumes)?;
        }
        let planned = round(&ops[3..4], 1, ready)?;
        require(
            ops[3].call == json!({"Window":[r.parent,r.inputs]})
                && ops[3].reply == json!({"Planned":r.plan})
                && ops[4].start >= planned,
            "different direct validation",
        )?;
        let call = if arm.draft() {
            json!({"DraftRun":[r.parent,r.commands]})
        } else {
            json!({"StageRun":[r.parent,r.commands]})
        };
        (4, 2, call, json!({"Voted":r.tip}))
    };
    require(
        control.volumes.iter().all(Option::is_some),
        "no matched voter identity control",
    )?;
    require(
        ops[..first].iter().all(|p| p.vote.is_none()),
        "unexpected planner vote",
    )?;
    for p in &ops[first..first + n] {
        require(
            p.call == call
                && if p.member == 2 {
                    p.reply.is_null()
                } else {
                    p.reply == answer
                },
            "wrong input, vote, head or outcome",
        )?;
    }
    for p in &ops[first + n..] {
        require(
            p.vote.is_none()
                && p.call == json!({"LearnRun":[r.tip,[0,1]]})
                && p.reply == json!({"Closed":[r.tip,r.receipts]}),
            "applied receipts or vote set changed",
        )?;
    }
    let mut cost = prices(ops, s, n)?;
    if let Some(changes) = &h.changes {
        cost.probes = Some(incremental::charge(ops, arm, changes, s.case.race)?);
    }
    Ok(cost)
}

pub(in crate::order_check) fn summarize(
    rows: &[(&Sample, &Wire)],
    budget: u64,
    study: Study,
) -> Result<Value> {
    let prices = rows
        .iter()
        .map(|(_, w)| w.vote.as_ref().ok_or_else(|| bad("no vote path")))
        .collect::<Result<Vec<_>>>()?;
    let med = |f: fn(&Cost) -> u64| median(&mut prices.iter().map(|p| f(p)).collect::<Vec<_>>());
    let mut result = json!({
        "exchanges":med(|c|c.calls),"measured_voters":2*prices.len(),
        "overlapping_drafts":prices.iter().map(|c|c.joint_drafts).sum::<u64>(),
        "no_ledger_fits":prices.iter().filter(|c|c.without_ledger<=budget).count(),
        "validation_fits":prices.iter().filter(|c|c.validation<=budget).count(),
        "prewrite_fits":prices.iter().filter(|c|c.prewrite<=budget).count(),
        "kernel_fits":prices.iter().filter(|c|c.kernel<=budget).count(),
        "min_no_ledger_ns":prices.iter().map(|c|c.without_ledger).min(),
        "min_validation_ns":prices.iter().map(|c|c.validation).min(),
        "min_prewrite_ns":prices.iter().map(|c|c.prewrite).min(),
        "medians_ns":{
            "inspect":med(|c|c.inspect),"planner":med(|c|c.planner),"before_vote":med(|c|c.before),
            "vote":med(|c|c.vote),"confirm":med(|c|c.confirm),"application":med(|c|c.apply),"after":med(|c|c.exit),
            "max_validation":med(|c|c.validation),"max_predecessor_and_encoding":med(|c|c.predecessor),
            "max_prewrite":med(|c|c.prewrite),"max_ledger":med(|c|c.ledger),"max_draft":med(|c|c.building),
            "summed_overlap":med(|c|c.overlap),"max_prewrite_plus_draft":med(|c|c.kernel),
            "without_ledger":med(|c|c.without_ledger)
        }
    });
    if matches!(study, Study::Incremental | Study::Cut) {
        result["physical"] = incremental::summary(&prices, budget)?;
    }
    if study == Study::Cut {
        result["frames"] = cut::summary(rows)?;
        let outside = |p: &Cost| p.before + p.confirm + p.exit;
        result["outside_both_rounds"] = json!({
            "min_ns":prices.iter().map(|p|outside(p)).min(),
            "median_ns":med(outside),
            "fits":prices.iter().filter(|p|outside(p)<=budget).count(),
        });
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
