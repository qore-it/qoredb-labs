//! Check every ledger entry against a separate allocation of repair and query traffic.

#[path = "topology-audit/model.rs"]
mod model;
#[cfg(test)]
#[path = "topology-audit/tests.rs"]
mod tests;
#[path = "topology-audit/verify.rs"]
mod verify;

use model::{Bill, Calendar, LAYOUTS, LOADS};
use serde::Serialize;
use serde_json::Value;
use std::error::Error;
use std::fs;
use std::process::ExitCode;
use verify::*;

const SPEC: &[u8] = include_bytes!("../../../../docs/research/topology-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/topology-protocol.md");
const FROZEN_PLAN: &str = "bac07cfb0467c7f596844c71431c8626a528a79c75f8ed8e26ab84d22c7a943b";
const CALENDARS: usize = 384;
const REPORT_SCHEMA: &str = "qoredb-topology/audit/v1";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    qualification_evidence: bool,
    plan_sha256: String,
    protocol_sha256: String,
    mix_sha256: String,
    repair_sha256: String,
    pages_sha256: String,
    ledger_sha256: String,
    cost_sha256: String,
    calendars: u64,
    rows: u64,
    bills: u64,
    boundaries: u64,
    oracle: u64,
    bodies: [u64; 5],
    layouts: u64,
    demands: u64,
    slows: u64,
}

fn run(mix: &[u8], repair: &[u8], pages: &[u8], ledger: &[u8], cost: &[u8]) -> Result<Report> {
    let plan = parse_object(SPEC, "plan")?;
    verify_plan(&plan)?;
    if plan["mix_sha256"] != sha(mix) {
        return issue("mix: digest does not match the frozen plan");
    }
    let pages_value = parse_object(pages, "pages")?;
    let bodies = verify_pages(&pages_value, &plan)?;
    let mix_value = parse_object(mix, "mix")?;
    let calendars = verify_mix(&mix_value)?;
    verify_repair(repair, &plan)?;
    let cost_value = parse_object(cost, "cost")?;
    let pages_sha = sha(pages);
    let ledger_sha = sha(ledger);
    let rows = calendars.len() as u64 * (LAYOUTS.len() * LOADS.len() * 2) as u64;
    verify_cost(&cost_value, &plan, &pages_sha, &ledger_sha, &bodies, rows)?;
    let oracle = verify_oracle(&calendars, &cost_value)?;
    let (rows, bills) = verify_ledger(&calendars, &bodies, ledger)?;
    Ok(Report {
        schema: REPORT_SCHEMA,
        qualification_evidence: false,
        plan_sha256: sha(SPEC),
        protocol_sha256: sha(PROTOCOL),
        mix_sha256: sha(mix),
        repair_sha256: sha(repair),
        pages_sha256: pages_sha,
        ledger_sha256: ledger_sha,
        cost_sha256: sha(cost),
        calendars: calendars.len() as u64,
        rows,
        bills,
        boundaries: rows + oracle,
        oracle,
        bodies,
        layouts: LAYOUTS.len() as u64,
        demands: LOADS.len() as u64,
        slows: 2,
    })
}

fn check_bill(actual: &Value, expected: Option<&Bill>, label: &str, name: &str) -> Result<bool> {
    match expected {
        None => {
            if !actual.is_null() {
                return issue(format!("{label}: {name} should be absent"));
            }
            Ok(false)
        }
        Some(bill) => {
            if actual != &bill.value() {
                return issue(format!("{label}: {name} bill mismatch"));
            }
            Ok(true)
        }
    }
}

fn check_row(
    row: &Value,
    calendar: &Calendar,
    layout: model::Layout,
    demand: model::Load,
    slow: u128,
    label: &str,
) -> Result<()> {
    if row.as_object().is_none_or(|v| v.len() != 10)
        || ["limit", "at", "next", "samples"]
            .iter()
            .any(|&k| row.get(k).is_none())
    {
        return issue(format!("{label}: unexpected row shape"));
    }
    if row.get("id").and_then(Value::as_u64) != Some(calendar.id) {
        return issue(format!("{label}: calendar id mismatch"));
    }
    if row.get("pb").and_then(Value::as_u64) != Some(u64::try_from(calendar.pb)?) {
        return issue(format!("{label}: size mismatch"));
    }
    if row.get("layout").and_then(Value::as_str) != Some(layout.name()) {
        return issue(format!("{label}: layout mismatch"));
    }
    if row.get("demand").and_then(Value::as_str) != Some(demand.name()) {
        return issue(format!("{label}: demand mismatch"));
    }
    if row.get("slow").and_then(Value::as_u64) != Some(slow as u64) {
        return issue(format!("{label}: slow-lane percentage mismatch"));
    }
    if row.get("timing").and_then(Value::as_bool) != Some(calendar.probe) {
        return issue(format!("{label}: timing flag mismatch"));
    }
    Ok(())
}

fn read(path: &str, context: &str) -> Result<Vec<u8>> {
    fs::read(path).map_err(|error| format!("{context}: cannot read {path}: {error}").into())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mix, repair, pages, ledger, cost] = args.as_slice() else {
        eprintln!("usage: topology-audit MIX REPAIR PAGES LEDGER COST");
        return ExitCode::from(1);
    };
    let inputs = (|| {
        Ok::<_, Box<dyn Error>>((
            read(mix, "mix")?,
            read(repair, "repair")?,
            read(pages, "pages")?,
            read(ledger, "ledger")?,
            read(cost, "cost")?,
        ))
    })();
    let (mix, repair, pages, ledger, cost) = match inputs {
        Ok(inputs) => inputs,
        Err(error) => {
            eprintln!("topology-audit: {error}");
            return ExitCode::from(1);
        }
    };
    match run(&mix, &repair, &pages, &ledger, &cost) {
        Ok(report) => match serde_json::to_string(&report) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("topology-audit: cannot serialize report: {error}");
                ExitCode::from(1)
            }
        },
        Err(error) => {
            eprintln!("topology-audit: {error}");
            ExitCode::from(1)
        }
    }
}
