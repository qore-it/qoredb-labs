//! Compare the two solvers on nonuniform prices, with at most one early object.
use super::{Plan, Result, reverse, sha256_hex, witness};
use qoredb_goals::{canonical::digest_of, prefix_space};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::Path, thread};

const PLAN: &[u8] = include_bytes!("../../../../../docs/research/ingress-advance.md");
const SPEC: &[u8] = include_bytes!("../../../../../docs/research/ingress-plan.json");
type Proof = (Plan, serde::de::IgnoredAny);

#[derive(Deserialize)]
struct Sample {
    generation: u64,
    k: u64,
    pieces: u64,
    local_ns: u64,
    resident_ns: u64,
    resident_prepare_ns: u64,
}

#[derive(Deserialize)]
struct Supply {
    id: usize,
    allowed: [bool; 4],
    pb: u64,
    slow: u64,
    shape: String,
}

#[derive(Deserialize)]
struct Storage {
    rows: Vec<Supply>,
}

fn check(p: &mut prefix_space::Plan, meter: &Sample, early: u32) -> Result<Option<String>> {
    for (i, j) in p.calendar.lanes[1].iter_mut().enumerate() {
        j.serial_ns = if early & (1 << i) == 0 {
            meter.local_ns + 160
        } else {
            meter.resident_ns + 352
        };
    }
    let answer = p.at_probe()?;
    let reversed = reverse::feasible(&p.calendar, "Pipeline", 32000);
    if answer.is_some() != reversed {
        return Err("changed placement solvers disagree".into());
    }
    if let Some(s) = answer {
        witness::check(&p.calendar, "Pipeline", &s, false)?;
        return Ok(Some(digest_of(&s.waves)?));
    }
    Ok(None)
}

fn placement(
    i: usize,
    dir: &Path,
    baseline: &Value,
    meters: &[Sample],
    storage: &[Supply],
) -> Result<Value> {
    let bytes = fs::read(dir.join(format!("{i}.json")))?;
    if baseline["proof_sha256"] != sha256_hex(&bytes) {
        return Err("unknown calendar".into());
    }
    let (original, _): Proof = serde_json::from_slice(&bytes)?;
    let mut plan = prefix_space::Plan {
        schema: "qoredb-goals/prefix-space/v1".into(),
        mode: prefix_space::Mode::Pipeline,
        calendar: original,
        reply_ns: 8000,
        turn_ns: 16000,
        mixed_stride: 4,
    };
    let n = plan.calendar.lanes[1].len();
    let all = (1u32 << n) - 1;
    for j in &mut plan.calendar.lanes[1] {
        j.held_bytes += 192;
    }
    let mut observed = vec![];
    let id = baseline["id"].as_u64().ok_or("id")? as usize;
    let deployments=storage.iter().filter(|r|r.id==id && i<48).map(|r|{
        json!({"pb":r.pb,"shape":r.shape,"slow":r.slow,"k8":r.allowed[1],"k16":r.allowed[2]})
    }).collect::<Vec<_>>();
    if deployments.len() != if i < 48 { 8 } else { 0 } {
        return Err("deployment count".into());
    }
    let mut solves = 0;
    for m in meters.iter().filter(|m| m.generation > 0) {
        let j = match m.k {
            8 => 1,
            16 => 2,
            _ => return Err("unknown width".into()),
        };
        plan.calendar.hold_bytes = 1_000_000 - 384 * (m.k - 1);
        let fresh = check(&mut plan, m, 0)?;
        let first = check(&mut plan, m, 1)?;
        let full = if n == 1 {
            first.clone()
        } else {
            check(&mut plan, m, all)?
        };
        solves += 2 + usize::from(n != 1);
        let limit = baseline["widths"][j]["limit"][0].as_u64().ok_or("limit")?;
        if fresh.is_some() != (m.local_ns + 160 <= limit)
            || full.is_some() != (m.resident_ns + 352 <= limit)
        {
            return Err("measured service contradicts earlier boundary".into());
        }
        let one_ready = (m.resident_prepare_ns * 5).div_ceil(4) <= 10_000_000;
        let all_ready = (m.resident_prepare_ns * n as u64 * 5).div_ceil(4) <= 10_000_000;
        let mut other = None;
        if fresh.is_none() && first.is_none() && one_ready {
            for b in 1..n {
                solves += 1;
                if let Some(proof) = check(&mut plan, m, 1 << b)? {
                    other = Some((b, proof));
                    break;
                }
            }
        }
        let policy = fresh.is_some() || (first.is_some() && one_ready);
        let oracle = policy || other.is_some();
        observed.push(json!({"k":m.k,"generation":m.generation,"pieces":m.pieces,
            "none":fresh.is_some(),"first":policy,"any":oracle,"all":all_ready&&full.is_some(),
            "prior_ns":(m.resident_prepare_ns*5).div_ceil(4),
            "proofs":[json!(fresh),json!(first),json!(other),json!(full)]}));
    }
    Ok(
        json!({"case":i,"id":id,"bulk":n,"one_extra_bytes":200000,"full_extra_bytes":n*200000,
        "deployments":deployments,"solves":solves,"observed":observed}),
    )
}

fn input(dir: &Path, name: &str) -> Result<(String, Value)> {
    let raw = fs::read(dir.join(name))?;
    let digest = sha256_hex(&raw);
    if !std::str::from_utf8(PLAN)?.contains(&digest) {
        return Err(format!("unbound input: {name}").into());
    }
    Ok((digest, serde_json::from_slice(&raw)?))
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let [data] = args else {
        return Err("usage: prefix-audit advance DATA".into());
    };
    let dir = Path::new(data);
    let (probe_sha, mut measurements) = input(dir, "probe.out")?;
    let (_, mut priced) = input(dir, "prices.out")?;
    let (_, bounds) = input(dir, "boundaries.out")?;
    let storage: Storage = serde_json::from_value(priced["storage"].take())?;
    let meters: Vec<Sample> = serde_json::from_value(measurements["rows"].take())?;
    let cal = dir.join("calendars");
    let mut rows = thread::scope(|scope| -> Result<Vec<Value>> {
        let mut handles = vec![];
        for j in 0..8 {
            let (folder, bound, clock, supply) = (&cal, &bounds, &meters, &storage.rows);
            handles.push(scope.spawn(move || -> Result<Vec<Value>> {
                (j..112)
                    .step_by(8)
                    .map(|i| placement(i, folder, &bound["rows"][i], clock, supply))
                    .collect()
            }));
        }
        let mut rows = vec![];
        for worker in handles {
            rows.extend(worker.join().map_err(|_| "advance worker failed")??);
        }
        Ok(rows)
    })?;
    rows.sort_by_key(|r| r["case"].as_u64());
    println!(
        "{}",
        json!({"schema":"qoredb-ingress/advance/v1","qualification_evidence":false,"plan_sha256":sha256_hex(SPEC),
        "extension_sha256":sha256_hex(PLAN),"probe_sha256":probe_sha,"rows":rows})
    );
    Ok(())
}
