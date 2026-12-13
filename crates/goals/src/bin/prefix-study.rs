//! Re-price the frozen two-lane offers under explicit release dependencies.
#[path = "mix-study/trace.rs"]
mod trace;

use qoredb_goals::{
    canonical::sha256_hex,
    prefix_space::{MODES, Mode, Plan, Schedule},
};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path, thread};
use trace::{Arm, Case, Config};

type Result<T> = std::result::Result<T, Box<dyn Error + Sync + Send>>;
const SPEC: &[u8] = include_bytes!("../../../../docs/research/prefix-plan.json");
const MIX: &[u8] = include_bytes!("../../../../docs/research/mix-plan.json");
const WORKERS: usize = 8;

fn stamp(s: &Schedule) -> Value {
    json!({"step":s.step_ns,"end":s.end_ns,"waves":s.waves.len(),"held":s.peak_bytes,
        "private":s.private_positions,"work":s.work_ns,"authority":s.publication_ns,"overlap":s.overlap_ns})
}

fn study(id: usize, prior: &Value, config: &Config, out: &Path, fresh: bool) -> Result<Value> {
    let [small, bulk] = if fresh {
        let n = (id / 64 + 1) * 400;
        [n, 10 - n / 200]
    } else {
        config.mixes[id / 64]
    };
    let case = Case {
        small,
        bulk,
        burst: id & 32 != 0,
        hot: id & 16 != 0,
        joint: id & 8 != 0,
        private: id & 4 != 0,
        arm: [Arm::Journal, Arm::Sliced, Arm::State, Arm::Split][id % 4],
    };
    let (calendar, work) = trace::make(case, config);
    let digest = sha256_hex(&serde_json::to_vec(&calendar)?);
    if prior["case"] != json!(case)
        || prior["id"] != id
        || prior["plan_sha256"] != digest
        || prior["work"] != json!(work)
    {
        return Err(format!("wrong calendar {id}").into());
    }
    let mut p = Plan {
        schema: "qoredb-goals/prefix-space/v1".into(),
        calendar,
        mode: Mode::Cut,
        reply_ns: config.first_read_ns,
        turn_ns: 16000,
        mixed_stride: 4,
    };
    let mut paths = vec![];
    let mut results = vec![];
    for mode in MODES {
        p.mode = mode;
        let (best, probe) = p.solve()?;
        if mode == Mode::Cut && json!(best.as_ref().map(|s| s.step_ns)) != prior["merge"]["step_ns"]
        {
            return Err(format!("Mix boundary mismatch {id}").into());
        }
        let mut timers = vec![];
        if matches!(mode, Mode::Pipeline | Mode::Turn) {
            for timer in [0, 32000] {
                let path = p.dispatch(timer)?;
                if path.is_some() && probe.is_none() {
                    return Err(format!("online beat exact {mode:?}/{id}").into());
                }
                timers.push(path);
            }
        }
        results.push(json!({"mode":mode,"max":best.as_ref().map(|s|s.step_ns),"probe":probe.as_ref().map(stamp),
           "timers":timers.iter().map(|s|s.as_ref().map(stamp)).collect::<Vec<_>>()}));
        paths.push((mode, best, probe, timers));
    }
    let bytes = serde_json::to_vec(&(p.calendar, paths))?;
    fs::write(out.join(format!("{id}.json")), &bytes)?;
    Ok(
        json!({"id":id,"case":case,"plan_sha256":digest,"proof_sha256":sha256_hex(&bytes),"results":results}),
    )
}

fn sweep(out: &Path, mix: &Value, cfg: &Config, fresh: bool) -> Result<Vec<Value>> {
    let name = if fresh { "fresh" } else { "primary" };
    let cases = mix[name]["timing"]["rows"]
        .as_array()
        .ok_or("missing Mix calendar")?;
    if cases.len() != if fresh { 256 } else { 192 } {
        return Err("wrong Mix case count".into());
    }
    let dir = out.join(name);
    fs::create_dir(&dir)?;
    let mut rows = thread::scope(|scope| -> Result<Vec<Value>> {
        let mut threads = vec![];
        let out = &dir;
        for first in 0..WORKERS {
            threads.push(scope.spawn(move || -> Result<Vec<Value>> {
                (first..cases.len())
                    .step_by(WORKERS)
                    .map(|i| study(i, &cases[i], cfg, out, fresh))
                    .collect()
            }));
        }
        let mut rows = vec![];
        for worker in threads {
            rows.extend(worker.join().map_err(|_| "worker failed")??);
        }
        Ok(rows)
    })?;
    rows.sort_by_key(|r| r["id"].as_u64());
    Ok(rows)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [input, dir] = args.as_slice() else {
        return Err("usage: prefix-study MIX FRESH_DIR".into());
    };
    let raw = fs::read(input)?;
    let spec: Value = serde_json::from_slice(SPEC)?;
    let cfg: Config = serde_json::from_slice(MIX)?;
    let mix: Value = serde_json::from_slice(&raw)?;
    if sha256_hex(&raw) != spec["mix_sha256"]
        || mix["profile"] != serde_json::from_slice::<Value>(MIX)?
        || spec["modes"] != json!(MODES)
        || cfg.timers_ns[2] != cfg.probe_ns
        || spec["reply_ns"] != cfg.first_read_ns
        || spec["turn_ns"] != 16000
        || spec["mixed_stride"] != 4
        || spec["online_ns"] != json!([0, 32000])
    {
        return Err("frozen input mismatch".into());
    }
    let out = Path::new(dir);
    fs::create_dir(out)?;
    let primary = sweep(out, &mix, &cfg, false)?;
    let fresh = sweep(out, &mix, &cfg, true)?;
    println!(
        "{}",
        json!({"schema":"qoredb-prefix/timing/v1","plan_sha256":sha256_hex(SPEC),"mix_sha256":spec["mix_sha256"],
        "qualification_evidence":false,"primary":primary,"fresh":fresh})
    );
    Ok(())
}
