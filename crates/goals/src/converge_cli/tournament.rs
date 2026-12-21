use super::{Cli, GoalError, Value, deploy, json, required, sha256_hex};
use qoredb_goals::tournament::{self, obligations};
use std::path::Path;

pub(super) const RUN: &[&str] = &[
    "plan",
    "prices",
    "upstream",
    "owner",
    "layout",
    "lifecycle",
    "native",
    "causal",
    "address",
    "out",
];
pub(super) const VERIFY: &[&str] = &[
    "plan",
    "prices",
    "upstream",
    "owner",
    "layout",
    "lifecycle",
    "native",
    "causal",
    "address",
    "report",
    "sha256",
];

pub(super) fn run(cli: &Cli) -> Result<Value, GoalError> {
    let read = |name: &str, max| deploy::read_regular(Path::new(required(cli, name)?), max, name);
    let plan = read("plan", 65536)?;
    let graph = plan == obligations::PLAN;
    if !graph && plan != tournament::PLAN {
        return Err(deploy::fail("wrong tournament plan"));
    }
    let mut inputs: [Vec<u8>; 8] = Default::default();
    for (name, slot) in RUN[1..9].iter().zip(&mut inputs) {
        *slot = read(name, 4 << 20)?;
    }
    let inputs = inputs.each_ref().map(Vec::as_slice);
    let verified = cli.command == "verify-tournament";
    let report = if verified {
        let verify = if graph {
            obligations::verify
        } else {
            tournament::verify
        };
        verify(inputs, &read("report", 4 << 20)?, required(cli, "sha256")?)?
    } else if graph {
        obligations::run(inputs)?
    } else {
        tournament::run(inputs)?
    };
    let raw = serde_json::to_vec(&report)?;
    if let Some(path) = cli.flags.get("out") {
        deploy::write_new(Path::new(path), &raw)?;
    } else if cli.json && !verified {
        return Ok(report);
    }
    let schema = if graph {
        "qoredb-goals/obligations-receipt/v1"
    } else {
        "qoredb-goals/tournament-receipt/v1"
    };
    Ok(json!({"schema":schema,"sha256":sha256_hex(&raw),
        "verified":verified,"summary":report["summary"],"plan_sha256":report["plan_sha256"],
        "frozen_sha256":report["frozen_sha256"],"qualification_evidence":false,"promotion":false}))
}
