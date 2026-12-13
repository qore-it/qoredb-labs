//! Physical local CPU trial for the Ingress 021 protocol, and its offline
//! verifier. No argument prints one probe JSON line; `verify` re-creates it.

#[path = "ingress-probe/controls.rs"]
mod controls;
#[path = "ingress-probe/gate.rs"]
mod gate;
#[path = "ingress-probe/predicates.rs"]
mod predicates;
#[path = "ingress-probe/record.rs"]
mod record;
#[path = "ingress-probe/role.rs"]
mod role;
#[cfg(test)]
#[path = "ingress-probe/tests.rs"]
mod tests;
#[path = "ingress-probe/verify.rs"]
mod verify;
#[path = "ingress-probe/worker.rs"]
mod worker;

use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::{Scope, Summary, body, root};
use record::{Probe, ROLES, Row, SCHEMA};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use worker::{Group, Round};

const PLAN: &[u8] = include_bytes!("../../../../docs/research/ingress-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/ingress-protocol.md");
const ADVANCE: Duration = gate::ADVANCE;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => match trial() {
            Ok(probe) => match serde_json::to_string(&probe) {
                Ok(line) => {
                    println!("{line}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("ingress-probe: {error}");
                    ExitCode::from(1)
                }
            },
            Err(message) => {
                eprintln!("ingress-probe: {message}");
                ExitCode::from(1)
            }
        },
        [command, path] if command == "verify" => {
            let (line, ok) = verify::verify_file(path);
            println!("{line}");
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        _ => {
            eprintln!("usage: ingress-probe\n       ingress-probe verify PROBE_JSON");
            ExitCode::from(2)
        }
    }
}

fn trial() -> Result<Probe, String> {
    let mut groups = [
        Group::spawn(record::WIDTHS[0])?,
        Group::spawn(record::WIDTHS[1])?,
    ];
    let mut rows = Vec::with_capacity(record::GENERATIONS * record::COMBOS.len());
    for generation in 0..record::GENERATIONS {
        for slot in 0..record::COMBOS.len() {
            let (k, pieces) = record::expected_combo(generation, slot);
            let group = if k == record::WIDTHS[0] {
                &mut groups[0]
            } else {
                &mut groups[1]
            };
            rows.push(round(group, k, pieces, generation as u64)?);
        }
    }
    Ok(Probe {
        schema: SCHEMA.into(),
        plan_sha256: sha256_hex(PLAN),
        protocol_sha256: sha256_hex(PROTOCOL),
        qualification_evidence: false,
        rows,
        controls: controls::evaluate()?,
    })
}

fn round(group: &mut Group, k: usize, pieces: usize, generation: u64) -> Result<Row, String> {
    let scope = Scope {
        object: 1,
        generation,
    };
    let setup = Instant::now();
    let source = body(generation);
    let streams: [Arc<Vec<u8>>; ROLES] = std::array::from_fn(|_| Arc::new(source.clone()));
    let resident_start = Instant::now();
    let residents: [Vec<u8>; ROLES] = std::array::from_fn(|_| source.clone());
    let resident_roots: [Summary; 3] = [
        root(scope, &residents[0], k).map_err(|message| message.to_string())?,
        root(scope, &residents[1], k).map_err(|message| message.to_string())?,
        root(scope, &residents[2], k).map_err(|message| message.to_string())?,
    ];
    let resident_prepare_ns = resident_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    let prepare_ns = setup.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    let arm = Instant::now();
    let round = Arc::new(Round::new(k, pieces, scope, resident_roots));
    group.dispatch(&round, &streams)?;
    wait_armed(&round)?;
    let arm_ns = arm.elapsed().as_nanos() as u64;
    let origin = Instant::now() + ADVANCE;
    round.gate.publish(origin);
    wait_round(&round, origin)?;
    round.collect(generation, prepare_ns, resident_prepare_ns, arm_ns)
}

fn wait_armed(round: &Arc<Round>) -> Result<(), String> {
    let deadline = Instant::now() + worker::ARM_WAIT;
    let workers = ROLES * round.k;
    while round.armed.load(Ordering::Acquire) < workers {
        if let Some(message) = round.failed() {
            return Err(message);
        }
        if Instant::now() >= deadline {
            round.fail("the pre-posted lane workers did not arm".into());
            return Err("the pre-posted lane workers did not arm".into());
        }
        std::thread::park_timeout(Duration::from_micros(20));
    }
    Ok(())
}

fn wait_round(round: &Arc<Round>, origin: Instant) -> Result<(), String> {
    let deadline = origin + worker::ROUND_WAIT;
    while !round.complete() {
        if let Some(message) = round.failed() {
            return Err(message);
        }
        if Instant::now() >= deadline {
            round.fail("the round deadline expired".into());
            return Err("the round deadline expired".into());
        }
        std::thread::park_timeout(Duration::from_micros(50));
    }
    match round.failed() {
        Some(message) => Err(message),
        None => Ok(()),
    }
}
