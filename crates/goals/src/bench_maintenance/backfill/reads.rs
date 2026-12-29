use super::{load::Clock, *};
use crate::bench_server::{protocol::BranchCut, report::summarize};
use std::sync::atomic::Ordering;

#[derive(Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
    pub due: u64,
    pub issue: u64,
    pub done: u64,
    pub cut: u64,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage_before: Option<u64>,
}

pub(super) fn cut(id: StoreId, sequence: u64) -> BranchCut {
    BranchCut {
        store_id: id,
        branch_id: id,
        branch: "main".into(),
        sequence,
    }
}

fn refusal(e: GoalError, covered: bool) -> Result<&'static str> {
    if !covered && let GoalError::Invalid(s) = &e {
        match s.as_str() {
            "service error limit: limit exceeded: search exceeds decoded byte budget" => {
                return Ok("decoded_limit");
            }
            "service error limit: limit exceeded: search exceeds examined budget" => {
                return Ok("examined_limit");
            }
            _ => (),
        }
    }
    Err(e)
}

fn ranked(client: &mut Connection, at: &BranchCut, covered: bool) -> Result<&'static str> {
    let answer = client.call(json!({"op":"search","cut":at,"text":model::TERM,
        "options":{"selector":"all","rows":3}}));
    match answer {
        Ok(page) => {
            model::check_search(&page, at)?;
            match page["path"].as_str() {
                Some("index") => Ok("index"),
                Some("scan") if !covered => Ok("scan"),
                _ => Err(GoalError::Invalid("unexpected ranked access path".into())),
            }
        }
        Err(e) => refusal(e, covered),
    }
}

pub(super) fn final_answers(c: &mut Connection, id: StoreId, head: u64) -> Result<()> {
    for at in [PREFIX_INDEX, SEED, head] {
        ensure(
            ranked(c, &cut(id, at), true)? == "index",
            "missing final index",
        )?;
    }
    Ok(())
}

pub(super) fn points(clock: &Clock, mut c: Connection) -> Result<Vec<Read>> {
    let mut reads = Vec::new();
    for i in 0..clock.plan.seconds * 20 {
        let due = 25_000 + i * 50_000;
        clock.wait(due)?;
        let issue = micros(clock.start);
        let receipt = clock.latest.load(Ordering::Acquire);
        let sequence = receipt >> 32;
        let slot = receipt & u32::MAX as u64;
        let ordinal = (i % 2) as usize;
        let row = model::request(slot);
        let found = c.point(&cut(clock.id, sequence), &row.mutations[ordinal].entity)?;
        let done = micros(clock.start);
        model::check_point(found, clock.id, sequence, slot, ordinal)?;
        reads.push(Read {
            due,
            issue,
            done,
            cut: sequence,
            path: "point".into(),
            coverage_before: None,
        });
    }
    Ok(reads)
}

pub(super) fn searches(clock: &Clock, mut c: Connection) -> Result<Vec<Read>> {
    let mut reads = Vec::new();
    for i in 0..clock.plan.seconds * 4 {
        let due = 125_000 + 250_000 * i;
        clock.wait(due)?;
        let issue = micros(clock.start);
        let prior = i.is_multiple_of(2);
        let pin = c.pin(prior.then_some(PREFIX_INDEX))?;
        ensure(
            pin == cut(clock.id, pin.sequence)
                && if prior {
                    pin.sequence == PREFIX_INDEX
                } else {
                    (SEED..=SEED + clock.plan.count()).contains(&pin.sequence)
                },
            "unexpected ranked cut",
        )?;
        let m = c.call(json!({"op":"maintenance"}))?;
        let through = m["text"]["through"]
            .as_u64()
            .ok_or_else(|| GoalError::Invalid("no ranked probe watermark".into()))?;
        ensure(
            m["store_id"] == json!(clock.id)
                && through >= PREFIX_INDEX
                && m["head"]
                    .as_u64()
                    .is_some_and(|n| n >= through && n >= pin.sequence),
            "inconsistent ranked probe watermark",
        )?;
        let path = ranked(&mut c, &pin, through >= pin.sequence)?;
        let done = micros(clock.start);
        reads.push(Read {
            due,
            issue,
            done,
            cut: pin.sequence,
            path: path.into(),
            coverage_before: clock.plan.paired().then_some(through),
        });
    }
    Ok(reads)
}

pub(super) fn summary(plan: Plan, points: &[Read], searches: &[Read]) -> Result<Value> {
    ensure(
        points.len() == plan.seconds as usize * 20 && searches.len() == plan.seconds as usize * 4,
        "lost scheduled reads",
    )?;
    let summarize_reads = |name: &str, rows: Vec<&Read>| {
        let elapsed = rows.iter().map(|r| r.done - r.due).collect::<Vec<_>>();
        let by_horizon = rows.iter().filter(|r| r.done <= plan.horizon()).count();
        let count = |path: &str| rows.iter().filter(|r| r.path == path).count();
        let refused = count("examined_limit") + count("decoded_limit");
        json!({"latency":summarize(name,&elapsed),"by_horizon":by_horizon,"refused":refused,
            "indexed":count("index"),"scans":count("scan"),"decoded_limit":count("decoded_limit"),
            "examined_limit":count("examined_limit"),"all_available_in_window":by_horizon==rows.len() && refused==0})
    };
    Ok(
        json!({"point":summarize_reads("point",points.iter().collect()),
        "historical":summarize_reads("historical",searches.iter().filter(|r|r.cut==PREFIX_INDEX).collect()),
        "current":summarize_reads("current",searches.iter().filter(|r|r.cut!=PREFIX_INDEX).collect())}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_error_is_not_a_zero_hit_or_a_generic_refusal() {
        let limit = || {
            GoalError::Invalid(
                "service error limit: limit exceeded: search exceeds decoded byte budget".into(),
            )
        };
        assert_eq!(refusal(limit(), false).unwrap(), "decoded_limit");
        assert!(refusal(limit(), true).is_err());
        for msg in [
            "service error limit: exceeded",
            "service error busy: busy",
            "connection closed",
        ] {
            assert!(refusal(GoalError::Invalid(msg.into()), false).is_err());
        }
    }
}
