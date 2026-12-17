//! Reconstruct physical validator probes from the fixed inputs, not the cost claims.
use super::*;
use history::Changes;

pub(in crate::order_check::wire) fn physical(p: &Pair, probes: u64, check: Value) -> Result<()> {
    let expected = (p.member != 2).then(|| json!({"probes":probes,"check":check}));
    require(
        p.probing == expected,
        "wrong lookup, binding reuse or change coverage",
    )
}

pub(in crate::order_check::wire) fn precheck(ops: &[Pair], h: &History, s: &Sample) -> Result<()> {
    let changes = h
        .changes
        .as_ref()
        .ok_or_else(|| bad("not an incremental study"))?;
    round(ops, 3, s.start_ns)?;
    for p in ops {
        require(
            p.vote.is_none()
                && p.call == json!({"Precheck":[h.initial,h.target.inputs]})
                && if p.member == 2 {
                    p.reply.is_null()
                } else {
                    p.reply == json!({"Prechecked":[h.initial,h.target.plan["work"]]})
                },
            "precheck changed the request, parent or observation work",
        )?;
        physical(p, changes.unique, Value::Null)?;
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
pub(super) struct Bill {
    before: u64,
    planner: u64,
    final_lookups: u64,
    replay: u64,
    touched: u64,
    changed: u64,
    bindings: u64,
}

pub(super) fn charge(ops: &[Pair], arm: Arm, c: &Changes, race: bool) -> Result<Bill> {
    let warm = arm.precheck();
    let lookups = match arm {
        Arm::Probe => c.touched,
        Arm::Delta | Arm::Inline | Arm::InlineSeal | Arm::Reference | Arm::ReferenceSeal => 0,
        _ => c.unique,
    };
    let replay = if arm.recheck() { 0 } else { c.replay };
    let touched = if warm { c.touched } else { 0 };
    let changed = if warm { c.changed } else { 0 };
    let bindings = if warm { c.bindings } else { 0 };
    let gap = u64::from(warm && race);
    let stats = if arm.recheck() {
        json!({"reused":warm,"positions":gap,"writes":gap,"touched":touched,
            "changed":changed,"rereads":lookups,"bindings":bindings})
    } else {
        Value::Null
    };
    let planner = if arm.ballot() { 0 } else { c.unique };
    for p in ops {
        if p.vote.is_some() {
            physical(p, lookups + replay, stats.clone())?;
        } else if p.call.get("Window").is_some() {
            physical(p, planner, Value::Null)?;
        } else {
            physical(p, 0, Value::Null)?;
        }
    }
    Ok(Bill {
        before: if warm { 2 * c.unique } else { 0 },
        planner,
        final_lookups: 2 * lookups,
        replay: 2 * replay,
        touched,
        changed,
        bindings,
    })
}

pub(super) fn summary(prices: &[&Cost], budget: u64) -> Result<Value> {
    let bill = prices
        .first()
        .and_then(|p| p.probes.as_ref())
        .ok_or_else(|| bad("missing recheck bill"))?;
    require(
        prices.iter().all(|p| p.probes.as_ref() == Some(bill)),
        "inconsistent work across repeated inputs",
    )?;
    let order = bill.planner + bill.final_lookups + bill.replay;
    let outside = |p: &Cost| p.before + p.confirm + p.apply + p.exit;
    Ok(json!({
        "per_window":{"precheck_probes":bill.before,"planner_probes":bill.planner,
            "voter_probes":bill.final_lookups,"draft_probes":bill.replay,
            "order_probes":order,"total_probes":order+bill.before},
        "per_prechecked_voter":{"touched":bill.touched,"changed":bill.changed,"bindings_reused":bill.bindings},
        "min_application_ns":prices.iter().map(|p|p.apply).min(),
        "application_fits":prices.iter().filter(|p|p.apply<=budget).count(),
        "min_outside_vote_ns":prices.iter().map(|p|outside(p)).min(),
        "outside_vote_fits":prices.iter().filter(|p|outside(p)<=budget).count()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::order_check::tests::sample;

    fn wide() -> (History, Sample) {
        let case = Case {
            wide: true,
            race: true,
            arm: Arm::Delta,
            bytes: 472,
            repeat: 0,
        };
        let h = history::build([9; 16], case, Study::Incremental).unwrap();
        let s = sample(case, &h);
        (h, s)
    }

    #[test]
    fn two_touched_observations_do_not_mean_two_changes() {
        let (h, s) = wide();
        let c = h.changes.as_ref().unwrap();
        assert_eq!(
            (c.unique, c.replay, c.touched, c.changed, c.bindings),
            (32, 128, 2, 1, 4)
        );
        assert_eq!(h.target.useful, 7552);
        assert_eq!(h.target.plan["work"]["hits"], 96);
        let mut survey: Vec<_> = (0..3)
            .map(|member| Pair {
                cut: None,
                member,
                call: json!({"Precheck":[h.initial,h.target.inputs]}),
                reply: if member == 2 {
                    Value::Null
                } else {
                    json!({"Prechecked":[h.initial,h.target.plan["work"]]})
                },
                start: 1,
                end: 4,
                bytes: 0,
                vote: None,
                probing: (member != 2).then(|| json!({"probes":32,"check":null})),
            })
            .collect();
        precheck(&survey, &h, &s).unwrap();
        survey[1].probing.as_mut().unwrap()["probes"] = json!(31);
        assert!(precheck(&survey, &h, &s).is_err());
        survey[1].probing = survey[0].probing.clone();
        survey[2].call["Precheck"][1][0]["reads"][0]["key"] = json!(0);
        assert!(precheck(&survey, &h, &s).is_err());
    }

    #[test]
    fn no_credit_for_rechecks_with_the_wrong_work_or_rival() {
        let (h, s) = wide();
        let changes = h.changes.unwrap();
        let (_, mut ops) = super::super::tests::example();
        for p in &mut ops {
            if p.member == 2 {
                continue;
            }
            let check = if p.vote.is_some() {
                json!({"reused":true,"positions":1,"writes":1,"touched":2,"changed":1,"rereads":0,"bindings":4})
            } else {
                Value::Null
            };
            p.probing = Some(json!({"probes":0,"check":check}));
        }
        let correct = charge(&ops, s.case.arm, &changes, true).unwrap();
        assert_eq!(
            (correct.before, correct.final_lookups, correct.replay),
            (64, 0, 0)
        );
        assert!(charge(&ops, Arm::Probe, &changes, true).is_err());
        assert!(charge(&ops, Arm::Delta, &changes, false).is_err());
        ops[1].probing.as_mut().unwrap()["check"]["bindings"] = json!(8);
        assert!(charge(&ops, s.case.arm, &changes, true).is_err());
    }
}
