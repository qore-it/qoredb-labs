//! Reverse verification of publication boundaries and causal release schedules.
#[path = "prefix-audit/advance.rs"]
mod advance;
#[path = "prefix-audit/ingress.rs"]
mod ingress;
#[path = "prefix-audit/reverse.rs"]
mod reverse;
#[path = "prefix-audit/splice.rs"]
mod splice;
#[path = "prefix-audit/stripes.rs"]
mod stripes;
#[path = "prefix-audit/tie.rs"]
mod tie;
#[path = "mix-audit/trace.rs"]
mod trace;
#[path = "prefix-audit/witness.rs"]
mod witness;

use qoredb_goals::{canonical::sha256_hex, envelope::Plan, prefix_space::Schedule};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path, thread};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/prefix-plan.json");
type PathSet = (
    String,
    Option<Schedule>,
    Option<Schedule>,
    Vec<Option<Schedule>>,
);
type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn price(report: &Value) -> Value {
    if report.is_null() {
        return Value::Null;
    }
    let mut value = report.clone();
    let obj = value.as_object_mut().unwrap();
    for k in ["max_reply", "shared_hot", "gated", "max_input_lag"] {
        obj.remove(k);
    }
    value
}

fn verify_run(p: &Plan, row: &Value, mode: &str, run: &PathSet) -> Result<Value> {
    let (label, best, probe, controls) = run;
    if label != mode
        || controls.len()
            != if matches!(mode, "Pipeline" | "Turn") {
                2
            } else {
                0
            }
    {
        return Err("wrong contract or timer count".into());
    }
    let mut checks = 1;
    let limit = best.as_ref().map(|s| s.step_ns);
    let boundary = if let Some(s) = best {
        let info = witness::check(p, mode, s, false)?;
        checks += 1;
        if !reverse::feasible(p, mode, s.step_ns) || reverse::feasible(p, mode, s.step_ns + 1) {
            return Err(format!("reverse disagrees on {mode} at {}", s.step_ns).into());
        }
        info
    } else {
        if reverse::feasible(p, mode, 0) {
            return Err(format!("false impossibility: {mode}").into());
        }
        Value::Null
    };
    let observed = if let Some(s) = probe {
        if s.step_ns != 32000 {
            return Err("incorrect probe".into());
        }
        witness::check(p, mode, s, false)?
    } else {
        Value::Null
    };
    if probe.is_some() != limit.is_some_and(|n| n >= 32000) {
        return Err("false probe fit or miss".into());
    }
    let mut timers = vec![];
    for (i, path) in controls.iter().enumerate() {
        if path.is_some() && probe.is_none() {
            return Err("missing optimum".into());
        }
        timers.push(witness::timer(p, mode, [0, 32000][i], "Greedy", path)?);
    }
    if row
        != &json!({"mode":mode,"max":limit,"probe":price(&observed),"timers":timers.iter().map(price).collect::<Vec<_>>()})
    {
        return Err("wrong summary".into());
    }
    Ok(json!({"mode":mode,"checks":checks,"best":boundary,"probe":observed,"timers":timers}))
}

fn audit(
    dir: &Path,
    id: usize,
    row: &Value,
    prior: &Value,
    mix: &Value,
    spec: &Value,
    fresh: bool,
) -> Result<Value> {
    let blob = fs::read(dir.join(format!("{id}.json")))?;
    if sha256_hex(&blob) != row["proof_sha256"] {
        return Err("changed proof".into());
    }
    let (p, runs): (Plan, Vec<PathSet>) = serde_json::from_slice(&blob)?;
    let work = trace::validate(id, &row["case"], &p, &mix["profile"], fresh)?;
    if work != prior["work"]
        || row["case"] != prior["case"]
        || row["id"] != id
        || row["plan_sha256"] != prior["plan_sha256"]
        || row["plan_sha256"] != sha256_hex(&serde_json::to_vec(&p)?)
        || row.as_object().is_none_or(|o| o.len() != 5)
        || runs.len() != 10
        || row["results"].as_array().is_none_or(|v| v.len() != 10)
        || trace::jobs(&p, [0, 0], p.lanes.each_ref().map(Vec::len)).any(|j| j.serial_ns % 4 != 0)
    {
        return Err("calendar, counts or work changed".into());
    }
    let mut results = vec![];
    for (i, run) in runs.iter().enumerate() {
        let mode = spec["modes"][i].as_str().ok_or("missing mode")?;
        results.push(verify_run(&p, &row["results"][i], mode, run)?);
    }
    let bound = |i: usize| results[i]["best"]["step"].as_u64();
    if bound(1) != prior["merge"]["step_ns"].as_u64() {
        return Err("wrong Cut control".into());
    }
    for (a, b) in [
        (0, 4),
        (1, 2),
        (2, 3),
        (3, 4),
        (1, 5),
        (5, 4),
        (6, 5),
        (7, 6),
        (7, 8),
        (8, 4),
        (4, 9),
    ] {
        if bound(a) > bound(b) {
            return Err(format!("invalid containment {a} -> {b}").into());
        }
    }
    Ok(json!({"id":id,"results":results}))
}

fn verify(base: &Path, raw: &Value, mix: &Value, spec: &Value, fresh: bool) -> Result<Vec<Value>> {
    let name = if fresh { "fresh" } else { "primary" };
    let dir = base.join(name);
    let count = if fresh { 256 } else { 192 };
    let rows = raw[name].as_array().ok_or("missing rows")?;
    let prior = mix[name]["timing"]["rows"]
        .as_array()
        .ok_or("missing prior")?;
    if prior.len() != count || rows.len() != count || fs::read_dir(&dir)?.count() != count {
        return Err("missing cases".into());
    }
    let mut reports = thread::scope(|scope| -> Result<Vec<Value>> {
        let mut threads = vec![];
        let dir = &dir;
        for worker in 0..8 {
            threads.push(scope.spawn(move || -> Result<Vec<Value>> {
                (worker..count)
                    .step_by(8)
                    .map(|id| {
                        audit(dir, id, &rows[id], &prior[id], mix, spec, fresh)
                            .map_err(|e| format!("{name} {id}: {e}").into())
                    })
                    .collect()
            }));
        }
        let mut reports = vec![];
        for h in threads {
            reports.extend(h.join().map_err(|_| "audit worker failed")??);
        }
        Ok(reports)
    })?;
    reports.sort_by_key(|x| x["id"].as_u64());
    Ok(reports)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().is_some_and(|s| s == "splice") {
        return splice::run(&args[1..]);
    }
    if args.first().is_some_and(|s| s == "advance") {
        return advance::run(&args[1..]);
    }
    if args.first().is_some_and(|s| s == "ingress") {
        return ingress::run(&args[1..]);
    }
    if args.first().is_some_and(|s| s == "tie") {
        return tie::run(&args[1..]);
    }
    if args.first().is_some_and(|s| s == "stripes") {
        return stripes::run(&args[1..]);
    }
    let [baseline, input, proofs] = args.as_slice() else {
        return Err("usage: prefix-audit MIX TIMING PROOFS".into());
    };
    let spec: Value = serde_json::from_slice(SPEC)?;
    let data = fs::read(baseline)?;
    let raw = fs::read(input)?;
    let timing: Value = serde_json::from_slice(&raw)?;
    if sha256_hex(&data) != spec["mix_sha256"]
        || timing["mix_sha256"] != spec["mix_sha256"]
        || timing["plan_sha256"] != sha256_hex(SPEC)
        || timing["qualification_evidence"] != false
        || timing["schema"] != "qoredb-prefix/timing/v1"
        || timing.as_object().is_none_or(|o| o.len() != 6)
    {
        return Err("changed study header".into());
    }
    let prior: Value = serde_json::from_slice(&data)?;
    let primary = verify(Path::new(proofs), &timing, &prior, &spec, false)?;
    let fresh = verify(Path::new(proofs), &timing, &prior, &spec, true)?;
    println!(
        "{}",
        json!({"schema":"qoredb-prefix/audit/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"timing_sha256":sha256_hex(&raw),"primary":primary,"fresh":fresh})
    );
    Ok(())
}
