//! Bounded in-memory falsifier: exact word references versus literal dictionaries.
//!
//! `frontier-terms PLAN HISTORY` validates the frozen plan workload against the
//! generated Span long log and prints one minified JSON record. It builds no
//! storage engine, runs no timing benchmark and makes no qualification claim.

#[path = "frontier-terms/control.rs"]
mod control;
#[path = "frontier-terms/corpus.rs"]
mod corpus;
#[path = "frontier-terms/evidence.rs"]
mod evidence;
#[path = "frontier-terms/grant.rs"]
mod grant;
#[path = "frontier-terms/index.rs"]
mod index;
#[path = "frontier-terms/model.rs"]
mod model;
#[path = "frontier-terms/parse.rs"]
mod parse;
#[path = "frontier-terms/probe.rs"]
mod probe;
#[path = "frontier-terms/query.rs"]
mod query;
#[path = "frontier-terms/recheck.rs"]
mod recheck;
#[path = "frontier-terms/report.rs"]
mod report;
#[path = "frontier-terms/witness.rs"]
mod witness;

#[cfg(test)]
#[path = "frontier-terms/control_tests.rs"]
mod control_tests;
#[cfg(test)]
#[path = "frontier-terms/corpus_tests.rs"]
mod corpus_tests;
#[cfg(test)]
#[path = "frontier-terms/index_tests.rs"]
mod index_tests;
#[cfg(test)]
#[path = "frontier-terms/model_tests.rs"]
mod model_tests;

use qoredb_goals::canonical::sha256_hex;
use serde_json::Value;
use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "\
frontier-terms — bounded exact term-reference versus literal falsifier

Usage:
  frontier-terms PLAN HISTORY

PLAN is the frozen frontier-space plan (schema, workload, byte prices).
HISTORY is the generated Span long log (read only). Prints one minified
JSON record on stdout. No storage engine, timing benchmark or qualification.
";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn number(value: &Value, key: &str) -> Result<u64> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("plan field {key} is missing or not a non-negative integer").into())
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("plan field {key} is missing or not a string").into())
}

fn plan_facts(bytes: &[u8]) -> Result<probe::PlanFacts> {
    qoredb_goals::frontier_space::Plan::parse(bytes)?;
    let plan: Value = serde_json::from_slice(bytes)?;
    let schema = text(&plan, "schema")?;
    if schema != "qoredb-goals/frontier-space/v1" {
        return Err(format!("unexpected plan schema {schema}").into());
    }
    if plan.get("qualification_evidence") == Some(&Value::Bool(true)) {
        return Err("plan declares qualification evidence; this falsifier cannot carry it".into());
    }
    let task = plan.get("task").ok_or("plan task is missing")?;
    let workload = plan.get("workload").ok_or("plan workload is missing")?;
    Ok(probe::PlanFacts {
        schema: schema.to_string(),
        task: text(task, "task")?.to_string(),
        failure_family: text(task, "failure_family")?.to_string(),
        payload_bps: number(&plan, "payload_bps")?,
        posting_bytes: number(&plan, "posting_bytes")?,
        term_bytes: number(&plan, "term_bytes")?,
        index_bytes_ns: number(&plan, "index_bytes_ns")?,
        workload_bytes: number(workload, "bytes")?,
        workload_versions: number(workload, "versions")?,
        workload_postings: number(workload, "postings")?,
        workload_vocabulary: number(workload, "vocabulary")?,
        workload_literal_bytes: number(workload, "literal_bytes")?,
    })
}

fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        print!("{USAGE}");
        return Ok(());
    }
    if args.len() != 2 {
        return Err(format!("expected PLAN and HISTORY\n\n{USAGE}").into());
    }
    let plan_path = Path::new(&args[0]);
    let history_path = Path::new(&args[1]);
    let plan_bytes = fs::read(plan_path)?;
    let history_bytes = fs::read(history_path)?;
    let plan = plan_facts(&plan_bytes)?;
    let history = parse::parse(&history_bytes)?;
    let report = probe::run(
        &history,
        &plan,
        &sha256_hex(&plan_bytes),
        &sha256_hex(&history_bytes),
    )
    .map_err(|message| -> Box<dyn std::error::Error + Send + Sync> { message.into() })?;
    println!("{}", serde_json::to_string(&report)?);
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("frontier-terms: {error}");
            ExitCode::FAILURE
        }
    }
}
