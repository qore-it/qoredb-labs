//! Replay the finite service certificates without calling the forward search.
#[path = "mix-audit/online.rs"]
mod online;
#[path = "mix-audit/reverse.rs"]
mod reverse;
#[path = "mix-audit/trace.rs"]
mod trace;

use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::envelope::{Plan, Report, Schedule};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/mix-plan.json");
type Proof = (Plan, Report, Vec<Option<Schedule>>);

fn price(plan: &Plan, schedule: &Option<Schedule>) -> Value {
    let Some(s) = schedule else {
        return Value::Null;
    };
    let mut replies = [0; 2];
    let mut prior = [0; 2];
    let mut largest = 0;
    for wave in &s.waves {
        let to = std::array::from_fn(|i| prior[i] + wave.take[i] as usize);
        let bytes = trace::jobs(plan, prior, to)
            .map(|j| j.held_bytes)
            .sum::<u64>();
        largest = largest.max(bytes);
        for i in 0..2 {
            if to[i] > prior[i] {
                replies[i] = replies[i].max(wave.end_ns + 8000 - plan.lanes[i][prior[i]].at_ns);
            }
        }
        prior = to;
    }
    json!({"step_ns":s.step_ns,"peak_bytes":s.peak_bytes,"end_ns":s.end_ns,"waves":s.waves.len(),
        "max_reply_ns":replies,"max_guarded_bytes":largest})
}

fn check(
    out: &Path,
    spec: &Value,
    row: &Value,
    id: usize,
    fresh: bool,
) -> Result<(u64, Plan, Report), Box<dyn Error>> {
    let bytes = fs::read(out.join(format!("{id}.json")))?;
    let (p, r, timers): Proof = serde_json::from_slice(&bytes)?;
    let digest = sha256_hex(&bytes);
    let work = trace::validate(id, &row["case"], &p, spec, fresh)
        .map_err(|e| format!("trace {id}: {e}"))?;
    if r.schema != "qoredb-goals/envelope-report/v1"
        || r.plan_sha256 != sha256_hex(&serde_json::to_vec(&p)?)
        || r.task != p.task
        || r.probe_ns != p.probe_ns
        || r.qualification_evidence
        || timers.len() != 6
    {
        return Err(format!("trace {id}: wrong binding or incomplete evidence").into());
    }
    let proofs = reverse::check(&p, &r).map_err(|e| format!("trace {id}: {e}"))?;
    let mut mask = 0;
    for (i, t) in timers.iter().enumerate() {
        let ns = spec["timers_ns"][i].as_u64().unwrap();
        let actual = online::simulate(&p, ns, false);
        if t != &actual {
            return Err(format!("trace {id}: invalid online path for timer {ns}").into());
        }
        if actual.is_some() {
            mask |= 1 << i;
        }
    }
    let expected = json!({"id":id,"case":row["case"],"work":work,"merge":price(&p,&r.merge),
        "ticket":price(&p,&r.ticket),"min_hold_bytes":r.min_hold_bytes,"timer_mask":mask,
        "plan_sha256":r.plan_sha256,"proof_sha256":digest});
    if row != &expected {
        return Err(format!("trace {id}: invalid prices or commitments").into());
    }
    Ok((proofs, p, r))
}

fn compare(mut p: Plan, step: u64) -> Value {
    p.probe_ns = step;
    let plain = p.dispatch(32_000).unwrap();
    let limited = p.dispatch_limited(32_000).unwrap();
    assert_eq!(plain, online::simulate(&p, 32_000, false));
    assert_eq!(limited, online::simulate(&p, 32_000, true));
    json!({"step_ns":step,"plain":price(&p,&plain),"limited":price(&p,&limited)})
}

fn counterexample() -> Value {
    let p = Plan {
        schema: "qoredb-goals/envelope/v1".into(),
        task: qoredb_goals::TaskKey::new("toy", "bulk-only"),
        width: 8,
        reserve_percent: 20,
        frame_ns: 1_150_000,
        probe_ns: 32000,
        hold_bytes: 1_000_000,
        lanes: [
            vec![],
            vec![
                qoredb_goals::envelope::Job {
                    at_ns: 0,
                    ready_ns: 0,
                    by_ns: 1_150_000,
                    serial_ns: 100_160,
                    held_bytes: 100_160,
                    after_other: 0,
                    hot: false
                };
                8
            ],
        ],
    };
    let result = compare(p, 32_000);
    assert!(result["plain"].is_object() && result["limited"].is_null());
    result
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let bytes = fs::read(args.next().ok_or("expected timing file")?)?;
    let dir = args.next().ok_or("expected proof directory")?;
    let report: Value = serde_json::from_slice(&bytes)?;
    let spec: Value = serde_json::from_slice(SPEC)?;
    let fresh = report["schema"] == "qoredb-mix/fresh/v1";
    if args.next().is_some()
        || (!fresh && report["schema"] != "qoredb-mix/timing/v1")
        || report["plan_sha256"] != sha256_hex(SPEC)
        || report["qualification_evidence"] != false
        || report.as_object().is_none_or(|r| r.len() != 4)
    {
        return Err("invalid study header or arguments".into());
    }
    let rows = report["rows"].as_array().ok_or("expected traces")?;
    if rows.len() != if fresh { 256 } else { 192 } || fs::read_dir(&dir)?.count() != rows.len() {
        return Err("incomplete study".into());
    }
    let mut proofs = 0;
    let mut contrasts = vec![];
    let steps: &[u64] = if fresh {
        &[16_000, 32_000, 64_000]
    } else {
        &[32_000]
    };
    for (id, row) in rows.iter().enumerate() {
        let (count, p, r) = check(Path::new(&dir), &spec, row, id, fresh)?;
        proofs += count;
        for &step in steps {
            let mut result = compare(p.clone(), step);
            let possible = r.merge.as_ref().is_some_and(|s| s.step_ns >= step);
            assert!(possible || (result["plain"].is_null() && result["limited"].is_null()));
            result["id"] = json!(id);
            result["possible"] = json!(possible);
            contrasts.push(result);
        }
    }
    println!(
        "{}",
        json!({"schema":"qoredb-mix/audit/v1","qualification_evidence":false,
        "timing_sha256":sha256_hex(&bytes),"cases":rows.len(),"timers":6*rows.len(),"reverse_checks":proofs,
        "counterexample":counterexample(),"contrasts":contrasts})
    );
    Ok(())
}
