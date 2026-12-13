//! Compile the frozen mixed traces, keeping every position and service receipt.
#[path = "mix-study/trace.rs"]
mod trace;

use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::envelope::{Plan, Schedule, search};
use serde::Serialize;
use serde_json::json;
use std::{env, error::Error, fs, path::Path};
use trace::{Arm, Case, Config};

const FROZEN: &[u8] = include_bytes!("../../../../docs/research/mix-plan.json");

#[derive(Serialize)]
struct Price {
    step_ns: u64,
    peak_bytes: u64,
    end_ns: u64,
    waves: usize,
    max_reply_ns: [u64; 2],
    max_guarded_bytes: u64,
}

fn price(cfg: &Config, plan: &Plan, s: &Schedule) -> Price {
    let mut at = [0; 2];
    let mut worst = [0; 2];
    let mut largest = 0;
    for wave in &s.waves {
        let mut bytes = 0;
        for side in 0..2 {
            let end = at[side] + wave.take[side] as usize;
            for job in &plan.lanes[side][at[side]..end] {
                let delay = wave.end_ns + cfg.first_read_ns - job.at_ns;
                worst[side] = worst[side].max(delay);
                bytes += job.held_bytes;
            }
            at[side] = end;
        }
        largest = largest.max(bytes);
    }
    assert_eq!(at, plan.lanes.each_ref().map(Vec::len));
    Price {
        step_ns: s.step_ns,
        peak_bytes: s.peak_bytes,
        end_ns: s.end_ns,
        waves: s.waves.len(),
        max_reply_ns: worst,
        max_guarded_bytes: largest,
    }
}

fn run(c: Case, cfg: &Config, out: &Path, id: usize) -> Result<serde_json::Value, Box<dyn Error>> {
    let (plan, work) = trace::make(c, cfg);
    let raw = serde_json::to_vec(&plan)?;
    let report = search(&raw)?;
    let timers = cfg
        .timers_ns
        .iter()
        .map(|&t| plan.dispatch(t))
        .collect::<Result<Vec<_>, _>>()?;
    let merge = report.merge.as_ref().map(|s| price(cfg, &plan, s));
    let ticket = report.ticket.as_ref().map(|s| price(cfg, &plan, s));
    let mask = timers
        .iter()
        .enumerate()
        .fold(0u32, |bits, (i, s)| bits | (u32::from(s.is_some()) << i));
    let step = merge.as_ref().map(|r| r.step_ns);
    assert!(ticket.as_ref().map(|r| r.step_ns) <= step);
    assert_eq!(
        step >= Some(cfg.probe_ns),
        report.min_hold_bytes.is_some_and(|b| b <= cfg.hold_bytes)
    );
    assert!(mask == 0 || step >= Some(cfg.probe_ns));
    let blob = serde_json::to_vec(&(&plan, &report, &timers))?;
    fs::write(out.join(format!("{id}.json")), &blob)?;
    Ok(
        json!({"id":id,"case":c,"work":work,"merge":merge,"ticket":ticket,
        "min_hold_bytes":report.min_hold_bytes,"timer_mask":mask,
        "plan_sha256":report.plan_sha256,"proof_sha256":sha256_hex(&blob)}),
    )
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let input = fs::read(args.next().ok_or("expected plan")?)?;
    let directory = args.next().ok_or("expected fresh proof directory")?;
    let fresh = match args.next() {
        None => false,
        Some(extra) if extra == "--fresh" => true,
        _ => return Err("expected optional --fresh".into()),
    };
    if args.next().is_some() || input != FROZEN {
        return Err("expected frozen Mix plan and one output directory".into());
    }
    let cfg: Config = serde_json::from_slice(&input)?;
    let out = Path::new(&directory);
    fs::create_dir(out)?;
    let mut rows = vec![];
    let mixes: &[[usize; 2]] = if fresh {
        &[[400, 8], [800, 6], [1200, 4], [1600, 2]]
    } else {
        &cfg.mixes
    };
    for &[small, bulk] in mixes {
        for bits in 0..16 {
            for arm in [Arm::Journal, Arm::Sliced, Arm::State, Arm::Split] {
                let c = Case {
                    small,
                    bulk,
                    burst: bits & 8 != 0,
                    hot: bits & 4 != 0,
                    joint: bits & 2 != 0,
                    private: bits & 1 != 0,
                    arm,
                };
                rows.push(run(c, &cfg, out, rows.len())?);
            }
        }
    }
    println!(
        "{}",
        json!({"schema":if fresh {"qoredb-mix/fresh/v1"} else {"qoredb-mix/timing/v1"},"qualification_evidence":false,
        "plan_sha256":sha256_hex(&input),"rows":rows})
    );
    Ok(())
}
