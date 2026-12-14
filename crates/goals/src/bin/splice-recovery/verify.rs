//! Read-only verification of the emitted report against the physical files.

use crate::controls;
use crate::driver;
use crate::model;
use crate::recover;
use crate::runner;
use crate::store::{self, Result};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::path::Path;

fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(Box::<dyn std::error::Error>::from(message.into()))
}

fn labels(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.keys().any(|key| key == "cut" || key == "shape") || map.values().any(labels)
        }
        Value::Array(items) => items.iter().any(labels),
        _ => false,
    }
}

fn check_no_labels(dir: &Path) -> Result<()> {
    for path in store::files(dir)? {
        if path.extension().is_some_and(|ext| ext == "json") {
            let value: Value = serde_json::from_slice(&store::read(&path)?)?;
            if labels(&value) {
                return fail(format!(
                    "a test label is exposed outside the driver: {}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

fn check(study: &Path, report: &Value) -> Result<()> {
    if report["schema"] != "qoredb-splice/recovery/v1"
        || report["qualification_evidence"] != json!(false)
        || report["plan_sha256"] != json!(sha256_hex(crate::PLAN))
        || report["protocol_sha256"] != json!(sha256_hex(crate::PROTOCOL))
    {
        return fail("report header or frozen digests changed");
    }
    if report["controls"]["all_held"] != json!(true) {
        return fail("controls are not all held");
    }
    let stored_controls: Value =
        serde_json::from_slice(&store::read(&study.join("controls.json"))?)?;
    let controls = controls::report_for(&study.join("controls"))?;
    if stored_controls != controls {
        return fail("stored controls differ from the physical control set");
    }
    let rows = report["rows"].as_array().ok_or("missing rows")?;
    let matrix = runner::matrix();
    if rows.len() != matrix.len() {
        return fail("row count is not 24");
    }
    let mut outcomes = Vec::with_capacity(rows.len());
    for (index, (layout, page, shape, cut)) in matrix.into_iter().enumerate() {
        let row = &rows[index];
        let cell = runner::Cell {
            index,
            layout,
            page,
            shape,
            cut,
        };
        let name = cell.name();
        if row["case"].as_str() != Some(name.as_str()) {
            return fail("wrong case name");
        }
        let outcome =
            runner::reconstruct(study, &cell).map_err(|error| format!("{name}: {error}"))?;
        if outcome.row != *row {
            return fail(format!("{name} physical files disagree with its row"));
        }
        outcomes.push(outcome);
    }
    let rebuilt = driver::assemble(outcomes, controls)?;
    if rebuilt != *report {
        return fail("rebuilt matrix, comparisons, counters or controls changed");
    }
    for row in rows {
        let case = row["case"].as_str().unwrap_or_default();
        let case_dir = study.join("cases").join(case);
        if !case_dir.join("recovery2.json").exists() {
            return fail(format!("{case} has no takeover record"));
        }
        if case_dir.join("vA").exists() || case_dir.join("issuer").exists() {
            return fail(format!("{case} still exposes a retired owner"));
        }
        check_no_labels(&case_dir.join(recover::C))?;
        if row["recovery2"]["replay_positions"]
            .as_u64()
            .unwrap_or(u64::MAX)
            > model::REPLAY_CAP
        {
            return fail(format!("{case} replay exceeds the control"));
        }
    }
    Ok(())
}

pub fn run(study: &Path) -> Result<()> {
    let bytes = match store::read(&study.join("report.json")) {
        Ok(bytes) => bytes,
        Err(error) => {
            println!(
                "{}",
                json!({"schema":"qoredb-splice/verify/v1","ok":false,"error":error.to_string()})
            );
            std::process::exit(1);
        }
    };
    let report: Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(error) => {
            println!(
                "{}",
                json!({"schema":"qoredb-splice/verify/v1","ok":false,"error":error.to_string()})
            );
            std::process::exit(1);
        }
    };
    if bytes.last() != Some(&b'\n')
        && bytes
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .count()
            != 1
    {
        println!(
            "{}",
            json!({"schema":"qoredb-splice/verify/v1","ok":false,"error":"report is not a single line"})
        );
        std::process::exit(1);
    }
    match check(study, &report) {
        Ok(()) => {
            println!(
                "{}",
                json!({
                    "schema":"qoredb-splice/verify/v1",
                    "ok":true,
                    "cells":report["rows"].as_array().map(Vec::len).unwrap_or(0),
                    "plan_sha256":report["plan_sha256"],
                    "protocol_sha256":report["protocol_sha256"],
                })
            );
            Ok(())
        }
        Err(error) => {
            println!(
                "{}",
                json!({"schema":"qoredb-splice/verify/v1","ok":false,"error":error.to_string()})
            );
            std::process::exit(1);
        }
    }
}
