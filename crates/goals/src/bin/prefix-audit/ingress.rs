use super::{Plan, Result, Schedule, reverse, sha256_hex, trace, witness};
use qoredb_goals::canonical::digest_of;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path, thread};

type Proof = (Plan, [[Option<Schedule>; 3]; 4]);
const SPEC: &[u8] = include_bytes!("../../../../../docs/research/ingress-plan.json");
const MODES: [&str; 3] = ["Pipeline", "Mixed", "Turn"];

fn verify(
    case: usize,
    dir: &Path,
    entry: &Value,
    mix: &Value,
    prices: &[BTreeSet<u64>; 4],
) -> Result<(usize, usize)> {
    let proof = fs::read(dir.join(format!("{case}.json")))?;
    let (p, paths): Proof = serde_json::from_slice(&proof)?;
    let fresh = case >= 48;
    let name = if fresh { "fresh" } else { "primary" };
    let id = (case - 48 * usize::from(fresh)) * 4 + 2;
    let prior = &mix[name]["timing"]["rows"][id];
    if entry["id"] != id
        || entry["case"] != case
        || entry["proof_sha256"] != sha256_hex(&proof)
        || prior["plan_sha256"] != digest_of(&p)?
        || entry["widths"].as_array().is_none_or(|r| r.len() != 4)
    {
        return Err("wrong calendar or digest".into());
    }
    if trace::validate(id, &prior["case"], &p, &mix["profile"], fresh)? != prior["work"] {
        return Err("incorrect State work".into());
    }
    let mut checked = 0;
    let mut timers = 0;
    for (j, choices) in paths.iter().enumerate() {
        let k = 4u64 << j;
        let row = &entry["widths"][j];
        let mut c = p.clone();
        let workspace = (k - 1) * 384;
        c.hold_bytes -= workspace;
        for bulk in &mut c.lanes[1] {
            bulk.held_bytes += 3 * 64;
        }
        let limits: [u64; 3] = serde_json::from_value(row["limit"].clone())?;
        if row["k"] != k || !limits.is_sorted_by(|a, b| a >= b) {
            return Err("wrong price ordering".into());
        }
        for (m, &ns) in limits.iter().enumerate() {
            if ns > p.frame_ns || (ns == 0) != choices[m].is_none() {
                return Err("invalid maximum".into());
            }
            if let Some(path) = &choices[m] {
                for bulk in &mut c.lanes[1] {
                    bulk.serial_ns = ns;
                }
                if path.step_ns != 32000 || !reverse::feasible(&c, MODES[m], 32000) {
                    return Err("optimistic worker price".into());
                }
                witness::check(&c, MODES[m], path, false)?;
                checked += 1;
            }
            for bulk in &mut c.lanes[1] {
                bulk.serial_ns = ns + 1;
            }
            if reverse::feasible(&c, MODES[m], 32000) {
                return Err("suboptimal worker price".into());
            }
            checked += 1;
        }
        let fill = row["fill"].as_array().ok_or("missing timer evidence")?;
        if fill.len() != prices[j].len() {
            return Err("wrong Fill coverage".into());
        }
        for (hit, &ns) in fill.iter().zip(&prices[j]) {
            for job in &mut c.lanes[1] {
                job.serial_ns = ns;
            }
            let expected = witness::fill_digest(&c)?;
            if hit != &json!([ns, expected]) || expected.is_some() && ns > limits[0] {
                return Err("changed causal schedule".into());
            }
            timers += 1;
        }
    }
    Ok((checked, timers))
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let [prior, graph, input, folder] = args else {
        return Err("usage: prefix-audit ingress MIX GRAPH BOUNDARIES DIR".into());
    };
    let prices = fs::read(graph)?;
    let original = fs::read(prior)?;
    let raw = fs::read(input)?;
    let spec: Value = serde_json::from_slice(SPEC)?;
    let points: Value = serde_json::from_slice(&prices)?;
    let data: Value = serde_json::from_slice(&raw)?;
    let directory = Path::new(folder);
    let rows = data["rows"].as_array().ok_or("no rows")?;
    if spec["mix_sha256"] != sha256_hex(&original)
        || data["graph_sha256"] != sha256_hex(&prices)
        || data["plan_sha256"] != sha256_hex(SPEC)
        || points["plan_sha256"] != data["plan_sha256"]
        || data["schema"] != "qoredb-ingress/boundary/v1"
        || data["qualification_evidence"] != false
        || data["modes"] != json!(MODES)
        || rows.len() != 112
        || fs::read_dir(directory)?.count() != 112
    {
        return Err("incomplete calendars or wrong binding".into());
    }
    let mix: Value = serde_json::from_slice(&original)?;
    let mut distinct: [BTreeSet<u64>; 4] = Default::default();
    for p in points["rows"].as_array().ok_or("missing graphs")? {
        let k = p["k"].as_u64().ok_or("width")?;
        let i = [4, 8, 16, 32]
            .iter()
            .position(|&x| x == k)
            .ok_or("invalid width")?;
        for price in p["times"].as_array().ok_or("missing prices")? {
            let ns = price.as_u64().ok_or("bad price")?;
            if !(1..=1_000_000).contains(&ns) {
                return Err("price out of bounds".into());
            }
            distinct[i].insert(ns);
        }
    }
    let (checked, timers) = thread::scope(|scope| -> Result<(usize, usize)> {
        let mut workers = vec![];
        for first in 0..8 {
            let source = &mix;
            let costs = &distinct;
            workers.push(scope.spawn(move || -> Result<(usize, usize)> {
                let (mut n, mut t) = (0, 0);
                for i in (first..112).step_by(8) {
                    let (a, b) = verify(i, directory, &rows[i], source, costs)
                        .map_err(|e| format!("calendar {i}: {e}"))?;
                    n += a;
                    t += b;
                }
                Ok((n, t))
            }));
        }
        let (mut n, mut t) = (0, 0);
        for w in workers {
            let (a, b) = w.join().map_err(|_| "audit worker failed")??;
            n += a;
            t += b;
        }
        Ok((n, t))
    })?;
    println!(
        "{}",
        json!({"schema":"qoredb-ingress/reverse/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"boundary_sha256":sha256_hex(&raw),"boundary_checks":112*4*3,
        "reverse_calls":checked,"causal_checks":timers})
    );
    Ok(())
}
