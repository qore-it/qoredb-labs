//! Charge the new summary workspace before reusing the earlier State calendars.
#[path = "mix-study/trace.rs"]
mod trace;

use qoredb_goals::{
    canonical::{digest_of, sha256_hex},
    prefix_space::{Mode, Plan, Schedule},
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, env, error::Error, fs, path::Path, thread};
use trace::{Arm, Case, Config};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/ingress-plan.json");
const MIX: &[u8] = include_bytes!("../../../../docs/research/mix-plan.json");
const MODES: [Mode; 3] = [Mode::Pipeline, Mode::Mixed, Mode::Turn];
const WIDTHS: [u64; 4] = [4, 8, 16, 32];
type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn calendar(index: usize, cfg: &Config, mix: &Value) -> Result<Plan> {
    let (family, position) = if index < 48 {
        ("primary", index)
    } else {
        ("fresh", index - 48)
    };
    let id = 4 * position + 2;
    let [small, bulk] = if index < 48 {
        cfg.mixes[position / 16]
    } else {
        let small = 400 * (1 + position / 16);
        [small, 10 - small / 200]
    };
    let case = Case {
        arm: [Arm::Journal, Arm::Sliced, Arm::State, Arm::Split][id % 4],
        burst: id & 32 != 0,
        hot: id & 16 != 0,
        joint: id & 8 != 0,
        private: id & 4 != 0,
        small,
        bulk,
    };
    let (calendar, work) = trace::make(case, cfg);
    let prior = &mix[family]["timing"]["rows"][id];
    if prior["id"] != id
        || prior["case"]["arm"] != "State"
        || prior["case"] != json!(case)
        || prior["work"] != json!(work)
        || prior["plan_sha256"] != digest_of(&calendar)?
        || cfg.timers_ns[2] != 32000
        || cfg.first_read_ns != 8000
    {
        return Err(format!("changed {family} calendar {id}").into());
    }
    Ok(Plan {
        schema: "qoredb-goals/prefix-space/v1".into(),
        calendar,
        mode: Mode::Pipeline,
        reply_ns: 8000,
        turn_ns: 16000,
        mixed_stride: 4,
    })
}

fn price(plan: &mut Plan, service: u64) {
    for job in &mut plan.calendar.lanes[1] {
        job.serial_ns = service;
    }
}

fn boundary(plan: &mut Plan, mode: Mode) -> Result<(u64, Option<Schedule>)> {
    plan.mode = mode;
    let (mut lo, mut hi) = (0, plan.calendar.frame_ns + 1);
    let mut best = None;
    while hi > lo + 1 {
        let mid = (hi + lo) / 2;
        price(plan, mid);
        if let Some(s) = plan.at_probe()? {
            lo = mid;
            best = Some(s);
        } else {
            hi = mid;
        }
    }
    Ok((lo, best))
}

fn prices(path: &Value, k: u64) -> Result<Vec<u64>> {
    let mut unique = BTreeSet::new();
    for r in path["rows"].as_array().ok_or("no paths")? {
        if r["k"] == k {
            for cost in r["times"].as_array().ok_or("no costs")? {
                let ns = cost.as_u64().ok_or("not a duration")?;
                if !(1..=1_000_000).contains(&ns) {
                    return Err("invalid service".into());
                }
                unique.insert(ns);
            }
        }
    }
    if unique.is_empty() {
        return Err("no prices at width".into());
    }
    Ok(unique.into_iter().collect())
}

fn case(i: usize, dir: &Path, source: &Value, cfg: &Config, table: &Value) -> Result<Value> {
    let base = calendar(i, cfg, source)?;
    let mut summary = vec![];
    let mut certificates = vec![];
    for k in WIDTHS {
        let mut p = base.clone();
        p.calendar.hold_bytes -= 3 * (2 * k - 2) * 64;
        for j in &mut p.calendar.lanes[1] {
            j.held_bytes += 192;
        }
        let mut limits = vec![];
        let mut paths = vec![];
        for mode in MODES {
            let (limit, path) = boundary(&mut p, mode)?;
            paths.push(path);
            limits.push(limit);
        }
        p.mode = Mode::Pipeline;
        let mut fill = vec![];
        for ns in prices(table, k)? {
            price(&mut p, ns);
            let hit = p.fill()?;
            if hit.is_some() && ns > limits[0] {
                return Err("causal result above optimum".into());
            }
            fill.push((ns, hit.as_ref().map(|s| digest_of(&s.waves)).transpose()?));
        }
        certificates.push(paths);
        summary.push(json!({"k":k,"limit":limits,"fill":fill}));
    }
    let raw = serde_json::to_vec(&(base.calendar, certificates))?;
    fs::write(dir.join(format!("{i}.json")), &raw)?;
    Ok(
        json!({"case":i,"id":if i<48 {4*i+2}else{4*(i-48)+2},"widths":summary,"proof_sha256":sha256_hex(&raw)}),
    )
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [mix, graph, proofs] = args.as_slice() else {
        return Err("usage: ingress-study MIX GRAPH FRESH_DIR".into());
    };
    let spec: Value = serde_json::from_slice(SPEC)?;
    let data = fs::read(mix)?;
    let bytes = fs::read(graph)?;
    let table: Value = serde_json::from_slice(&bytes)?;
    if sha256_hex(&data) != spec["mix_sha256"]
        || table["schema"] != "qoredb-ingress/paths/v1"
        || table["plan_sha256"] != sha256_hex(SPEC)
        || table["qualification_evidence"] != false
    {
        return Err("wrong price sources".into());
    }
    let cfg: Config = serde_json::from_slice(MIX)?;
    let source: Value = serde_json::from_slice(&data)?;
    let dir = Path::new(proofs);
    fs::create_dir(dir)?;
    let mut rows = thread::scope(|scope| -> Result<Vec<Value>> {
        let mut handles = vec![];
        for first in 0..8 {
            let (prior, config, graph) = (&source, &cfg, &table);
            handles.push(scope.spawn(move || -> Result<Vec<Value>> {
                (first..112)
                    .step_by(8)
                    .map(|i| case(i, dir, prior, config, graph))
                    .collect()
            }));
        }
        let mut rows = vec![];
        for handle in handles {
            rows.extend(handle.join().map_err(|_| "failed search")??);
        }
        Ok(rows)
    })?;
    rows.sort_by_key(|r| r["case"].as_u64());
    println!(
        "{}",
        json!({"schema":"qoredb-ingress/boundary/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"graph_sha256":sha256_hex(&bytes),"modes":MODES,"rows":rows})
    );
    Ok(())
}
