//! Audit `qoredb-goals frontier-space` rows against the frozen ledger.
//!
//! `frontier-audit PLAN FRESH_JSONL` reads the exact plan and the emitted row
//! file, recomputes every rate, charge, floor, refusal flag, common provision
//! scale and search-rate bound independently, and prints one compact JSON
//! record. Hot publication clocks belong to `frontier-clocks`, not here.

#[path = "frontier-audit/audit.rs"]
mod audit;
#[path = "frontier-audit/grid.rs"]
mod grid;
#[path = "frontier-audit/model.rs"]
mod model;
#[cfg(test)]
#[path = "frontier-audit/tests.rs"]
mod tests;

use qoredb_goals::TaskKey;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::frontier_space::Plan;
use serde::Serialize;
use std::error::Error;
use std::fs;
use std::process::ExitCode;

const SCHEMA: &str = "qoredb-frontier/audit/v1";

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    plan_sha256: String,
    rows_sha256: String,
    qualification_evidence: bool,
    task: TaskKey,
    designs: u64,
    scenarios: u64,
    rows: u64,
    expected_rows: u64,
    coverage: [&'static str; 5],
    checked_limits: u64,
    checked_cards: u64,
    checked_bills: u64,
    checked_floors: u64,
    checked_fits: u64,
    checked_ppm: u64,
    checked_qps: u64,
    cold_fits: [u64; 5],
    cached_fits: [u64; 5],
    mismatched_rows: u64,
    ok: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    issues: Vec<String>,
}

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn run(plan_path: &str, rows_path: &str) -> Result<Report> {
    let plan_bytes = fs::read(plan_path)?;
    let plan = Plan::parse(&plan_bytes)?;
    let rows_bytes = fs::read(rows_path)?;
    let text = std::str::from_utf8(&rows_bytes)?;
    let expected = grid::expected(&plan);
    let designs = grid::designs().len() as u64;
    let scenarios = expected.len() as u64 / designs;
    let check = audit::verify(&plan, text, &expected);
    let expected_rows = expected.len() as u64;
    let ok = check.issues.total == 0 && check.rows == expected_rows;
    Ok(Report {
        schema: SCHEMA,
        plan_sha256: sha256_hex(&plan_bytes),
        rows_sha256: sha256_hex(&rows_bytes),
        qualification_evidence: false,
        task: plan.task.clone(),
        designs,
        scenarios,
        rows: check.rows,
        expected_rows,
        coverage: model::COVERAGE,
        checked_limits: check.tally.limits,
        checked_cards: check.tally.cards,
        checked_bills: check.tally.bills,
        checked_floors: check.tally.floors,
        checked_fits: check.tally.fits,
        checked_ppm: check.tally.ppm,
        checked_qps: check.tally.qps,
        cold_fits: check.tally.cold,
        cached_fits: check.tally.cached,
        mismatched_rows: check.tally.mismatched,
        ok,
        issues: check.issues.shown,
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [plan, rows] = args.as_slice() else {
        eprintln!("usage: frontier-audit PLAN FRESH_JSONL");
        return ExitCode::from(2);
    };
    let report = match run(plan, rows) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("frontier-audit: {error}");
            return ExitCode::from(1);
        }
    };
    let ok = report.ok;
    match serde_json::to_string(&report) {
        Ok(line) => println!("{line}"),
        Err(error) => {
            eprintln!("frontier-audit: {error}");
            return ExitCode::from(1);
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    }
}
