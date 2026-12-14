//! Exact maximum affordable service and matched causal Fill under splice pressure.
use super::{Plan, Result, reverse, sha256_hex, trace, witness};
use qoredb_goals::{
    canonical::digest_of,
    prefix_space::{self, Mode},
    splice::{
        fixture,
        plan::{Price, price},
        shapes,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path, thread};

const SPEC: &[u8] = include_bytes!("../../../../../docs/research/splice-plan.json");
const MODES: [(Mode, &str); 3] = [
    (Mode::Pipeline, "Pipeline"),
    (Mode::Mixed, "Mixed"),
    (Mode::Turn, "Turn"),
];
const FLIGHTS: [u64; 4] = [0, 250, 1000, 5000];
const STEP: u64 = 32000;

#[derive(Serialize)]
struct Variant {
    shape: String,
    price: Price,
    held_extra: u64,
    ns: Vec<u64>,
}

#[derive(Deserialize)]
struct Trial {
    shape: String,
    page: u32,
    generation: usize,
    warmup: bool,
    debit_ns: u64,
    elapsed_ns: u64,
}

fn variants(dir: &Path, spec: &Value) -> Result<(String, Vec<Variant>)> {
    let data = fs::read(dir.join("chronology.json"))?;
    let mut trial: Value = serde_json::from_slice(&data)?;
    let digest = sha256_hex(&data);
    let verified: Value = serde_json::from_slice(&fs::read(dir.join("verified.out"))?)?;
    if trial["plan_sha256"] != sha256_hex(SPEC)
        || trial["qualification_evidence"] != false
        || verified["probe_sha256"] != digest
        || verified["ok"] != true
        || verified["timed"] != 620
    {
        return Err("unverified splice chronology".into());
    }
    let trials: Vec<Trial> = serde_json::from_value(trial["rows"].take())?;
    let pages: Vec<u32> = serde_json::from_value(spec["pages"].clone())?;
    let arms: Vec<String> = serde_json::from_value(spec["shapes"].clone())?;
    if trials.len() != 640 || spec["flights_ns"] != json!(FLIGHTS) || spec["probe_ns"] != STEP {
        return Err("unexpected splice design".into());
    }
    let mut variants = vec![];
    for page in pages {
        for shape in &arms {
            let edits = shapes(&fixture(shape, 1)?)?;
            let price = price(100000, page, &edits)?;
            let mut ns = vec![price.zero_ns];
            for (i, r) in trials
                .iter()
                .filter(|r| r.page == page && r.shape == *shape)
                .enumerate()
            {
                if r.generation != i
                    || r.warmup != (i == 0)
                    || r.elapsed_ns > 10_000_000_000
                    || r.debit_ns != r.elapsed_ns + price.command_bytes + 160
                {
                    return Err("bad observation price".into());
                }
                if i > 0 {
                    ns.push(r.debit_ns);
                }
            }
            if ns.len() != 32 {
                return Err("missing observed prices".into());
            }
            let held_extra = 192 + 3 * (96 + 12 * edits.len() as u64);
            variants.push(Variant {
                shape: shape.clone(),
                price,
                held_extra,
                ns,
            });
        }
    }
    Ok((digest, variants))
}

fn reprice(plan: &mut prefix_space::Plan, ns: u64) {
    for j in &mut plan.calendar.lanes[1] {
        j.serial_ns = ns;
    }
}

fn maximum(
    plan: &mut prefix_space::Plan,
    mode: Mode,
    name: &str,
    hint: u64,
) -> Result<(u64, Option<String>)> {
    plan.mode = mode;
    let (mut lo, mut hi) = (0, plan.calendar.frame_ns + 1);
    let mut proof = None;
    let mut probe = hint.max(1);
    while hi - lo > 1 {
        reprice(plan, probe);
        if let Some(s) = plan.at_probe()? {
            lo = probe;
            proof = Some(s);
        } else {
            hi = probe;
        }
        probe = if lo == hint && probe == lo {
            lo + 1
        } else {
            (lo + hi) / 2
        };
    }
    reprice(plan, lo + 1);
    if reverse::feasible(&plan.calendar, name, STEP) {
        return Err("splice limit understated".into());
    }
    if let Some(s) = proof {
        reprice(plan, lo);
        if !reverse::feasible(&plan.calendar, name, STEP) {
            return Err("splice limit overstated".into());
        }
        witness::check(&plan.calendar, name, &s, false)?;
        Ok((lo, Some(digest_of(&s.waves)?)))
    } else {
        Ok((0, None))
    }
}

fn schedule(p: &Plan, variant: &Variant, hints: [u64; 3]) -> Result<Value> {
    let mut plan = prefix_space::Plan {
        schema: "qoredb-goals/prefix-space/v1".into(),
        mode: Mode::Pipeline,
        calendar: p.clone(),
        reply_ns: 8000,
        turn_ns: 16000,
        mixed_stride: 4,
    };
    plan.calendar.hold_bytes -= variant.price.workspace_bytes;
    for bulk in &mut plan.calendar.lanes[1] {
        bulk.held_bytes += variant.held_extra;
    }
    let mut caps = vec![];
    let mut proofs = vec![];
    for ((mode, name), hint) in MODES.into_iter().zip(hints) {
        let (limit, root) = maximum(&mut plan, mode, name, hint)?;
        caps.push(limit);
        proofs.push(root);
    }
    if !caps.is_sorted_by(|x, y| x >= y) {
        return Err("invalid contract nesting".into());
    }
    plan.mode = Mode::Pipeline;
    let mut fill = [0u32; 4];
    for (i, ns) in variant.ns.iter().enumerate() {
        for (l, flight) in FLIGHTS.iter().enumerate() {
            let cost = ns + flight;
            reprice(&mut plan, cost);
            let actual = plan.fill()?;
            witness::timer(&plan.calendar, "Pipeline", 0, "Fill", &actual)?;
            if actual.is_some() {
                if cost > caps[0] {
                    return Err("causal success above exact cap".into());
                }
                fill[l] |= 1u32 << i;
            }
        }
    }
    Ok(json!({"limit":caps,"proof":proofs,"fill":fill}))
}

fn calendar(
    dir: &Path,
    i: usize,
    bound: &Value,
    mix: &Value,
    variants: &[Variant],
) -> Result<Value> {
    let raw = fs::read(dir.join(format!("calendars/{i}.json")))?;
    let (p, _): (Plan, serde::de::IgnoredAny) = serde_json::from_slice(&raw)?;
    let transfer = i >= 48;
    let id = 4 * (i - 48 * usize::from(transfer)) + 2;
    let profile = if transfer { "fresh" } else { "primary" };
    let prior = &mix[profile]["timing"]["rows"][id];
    if bound["case"] != i
        || bound["id"] != id
        || bound["proof_sha256"] != sha256_hex(&raw)
        || prior["plan_sha256"] != digest_of(&p)?
        || trace::validate(id, &prior["case"], &p, &mix["profile"], transfer)? != prior["work"]
    {
        return Err("incorrect State proof".into());
    }
    let hints = serde_json::from_value(bound["widths"][1]["limit"].clone())?;
    let mut results = vec![];
    for v in variants {
        results.push(schedule(&p, v, hints)?);
    }
    Ok(json!({"case":i,"id":id,"bulk":p.lanes[1].len(),"transfer":transfer,"variants":results}))
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let [data] = args else {
        return Err("usage: prefix-audit splice DATA".into());
    };
    let dir = Path::new(data);
    let spec: Value = serde_json::from_slice(SPEC)?;
    let input = |file: &str, field: &str| -> Result<Value> {
        let raw = fs::read(dir.join(file))?;
        if sha256_hex(&raw) != spec[field] {
            return Err(format!("changed {file}").into());
        }
        Ok(serde_json::from_slice(&raw)?)
    };
    let mix = input("mix.json", "mix_sha256")?;
    let bounds = input("boundaries.out", "boundaries_sha256")?;
    let (clock, variants) = variants(dir, &spec)?;
    if variants.len() != 20 || fs::read_dir(dir.join("calendars"))?.count() != 112 {
        return Err("missing case or variant".into());
    }
    let mut rows = thread::scope(|scope| -> Result<Vec<Value>> {
        let mut workers = vec![];
        for start in 0..12 {
            let (prices, old, prior) = (&variants, &bounds, &mix);
            workers.push(scope.spawn(move || -> Result<Vec<Value>> {
                (start..112)
                    .step_by(12)
                    .map(|i| {
                        calendar(dir, i, &old["rows"][i], prior, prices)
                            .map_err(|e| format!("splice calendar {i}: {e}").into())
                    })
                    .collect()
            }));
        }
        let mut rows = vec![];
        for handle in workers {
            rows.extend(handle.join().map_err(|_| "splice worker failed")??);
        }
        Ok(rows)
    })?;
    rows.sort_by_key(|r| r["case"].as_u64());
    println!(
        "{}",
        json!({"schema":"qoredb-splice/schedule/v1","plan_sha256":sha256_hex(SPEC),
        "qualification_evidence":false,"probe_sha256":clock,"variants":variants,"rows":rows,
        "modes":["Pipeline","Mixed","Turn"],"flights_ns":FLIGHTS,
        "boundaries":112*20*3,"causal":112*20*4*32})
    );
    Ok(())
}
