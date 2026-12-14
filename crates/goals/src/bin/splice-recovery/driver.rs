//! 24-cell matrix, layout comparisons and the single-line report.

use crate::controls;
use crate::model::{self, Layout, Shape};
use crate::runner::{self, CaseOutcome};
use crate::store::{self, Result};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::path::Path;

pub const CHECKS: [&str; 16] = [
    "three_authorities_agree",
    "prior_and_fork",
    "intent_bound",
    "replay_bounded",
    "log_replays_edits",
    "missing_not_miss",
    "exactly_once",
    "feed_ordered",
    "withdrawal_failed_closed",
    "stale_backup_fenced",
    "single_survivor_not_authorization",
    "reprotected_before_release",
    "retired_outside_view",
    "no_label_access",
    "b_not_rejection",
    "replacement_exact",
];

fn sum(rows: &[Value], path: &[&str]) -> u64 {
    rows.iter()
        .map(|row| {
            let mut value = row;
            for key in path {
                value = &value[*key];
            }
            value.as_u64().unwrap_or(0)
        })
        .sum()
}

pub fn study(out: &Path) -> Result<()> {
    let plan: Value = serde_json::from_slice(crate::PLAN)?;
    crate::plan_checks(&plan)?;
    let plan_sha256 = sha256_hex(crate::PLAN);
    if plan_sha256 != crate::FROZEN_PLAN_SHA256 {
        return Err("the profile does not match the frozen digest".into());
    }
    store::fresh(out)?;
    store::ensure_dir(&out.join("cases"))?;
    store::ensure_dir(&out.join("retired"))?;
    let control_report = controls::run(out)?;
    let outcomes = cells(out, &plan_sha256, &sha256_hex(crate::PROTOCOL))?;
    let report = assemble(outcomes, control_report)?;
    let bytes = serde_json::to_vec(&report)?;
    store::put(&out.join("report.json"), &bytes)?;
    println!("{}", String::from_utf8(bytes)?);
    Ok(())
}

pub fn cells(out: &Path, plan_sha256: &str, protocol_sha256: &str) -> Result<Vec<CaseOutcome>> {
    let mut outcomes = Vec::with_capacity(24);
    for (index, (layout, page, shape, cut)) in runner::matrix().into_iter().enumerate() {
        let cell = runner::Cell {
            index,
            layout,
            page,
            shape,
            cut,
        };
        outcomes.push(runner::run_case(out, &cell, plan_sha256, protocol_sha256)?);
    }
    Ok(outcomes)
}

pub fn assemble(outcomes: Vec<CaseOutcome>, control_report: Value) -> Result<Value> {
    let rows: Vec<Value> = outcomes.into_iter().map(|item| item.row).collect();
    let matrix = runner::matrix();
    if rows.len() != matrix.len() {
        return Err("the trial did not run all 24 cells".into());
    }
    for (row, (layout, page, shape, cut)) in rows.iter().zip(&matrix) {
        if row["layout"] != layout.name()
            || row["page"] != json!(page)
            || row["shape"] != shape.name()
            || row["cut"] != cut.name()
        {
            return Err("a row sits at the wrong matrix position".into());
        }
        for name in CHECKS {
            if row["checks"][name] != json!(true) {
                return Err(format!("{} failed check {name}", row["case"]).into());
            }
        }
    }

    let mut comparisons = Vec::new();
    for page in model::PAGES {
        for shape in Shape::ALL {
            let picked: Vec<&Value> = rows
                .iter()
                .filter(|row| row["page"] == json!(page) && row["shape"] == shape.name())
                .collect();
            if picked.len() != Layout::ALL.len() * model::Cut::ALL.len() {
                return Err("a page/shape row is missing an authority".into());
            }
            let body = &picked[0]["scan"]["reference_sha256"];
            let same_body = picked
                .iter()
                .all(|row| &row["scan"]["reference_sha256"] == body);
            let decided: Vec<&&Value> = picked
                .iter()
                .filter(|row| row["recovery2"]["verdict"] == "Decided")
                .collect();
            let same_answer = decided
                .iter()
                .all(|row| row["recovery2"]["answer"] == decided[0]["recovery2"]["answer"]);
            let same_seal = picked.iter().all(|row| {
                row["scan"]["target_seal_sha256"] == picked[0]["scan"]["target_seal_sha256"]
            });
            if !same_body || !same_answer || !same_seal || decided.len() != 9 {
                return Err(format!(
                    "authorities disagree on the content or posting at {page}/{}",
                    shape.name()
                )
                .into());
            }
            comparisons.push(json!({
                "page":page,"shape":shape.name(),
                "body_identical_across_layouts":same_body,
                "answer_identical_across_decided_layouts":same_answer,
                "seal_identical_across_layouts":same_seal,
                "body_sha256":body,
            }));
        }
    }
    let mut pairs = Vec::new();
    for group in rows.as_chunks::<4>().0 {
        let (one, both) = (&group[1], &group[2]);
        if one["survivor"] != both["survivor"]
            || one["recovery1"] != both["recovery1"]
            || one["recovery2"] != both["recovery2"]
            || one["private_fork_sha256"] != both["private_fork_sha256"]
        {
            return Err("one and both survivors distinguishable".into());
        }
        pairs.push(json!({"layout":one["layout"],"shape":one["shape"],"survivor":one["survivor"]["sha256"]}));
    }

    let counts = json!({
        "cells":rows.len(),
        "layouts":3,"pages":model::PAGES.len(),"shapes":2,"cuts":4,
        "decided":rows.iter().filter(|row| row["recovery2"]["verdict"] == "Decided").count(),
        "unknown":rows.iter().filter(|row| row["recovery2"]["verdict"] == "Unknown").count(),
        "publisher_sigkills":rows.iter().filter(|row| row["publisher"]["signal"] == json!(9)).count(),
        "recovery_sigkills":rows.iter().filter(|row| row["recovery1"]["signal"] == json!(9)).count(),
        "writes":sum(&rows,&["work","writes"]),
        "bytes":sum(&rows,&["work","bytes"]),
        "syncs":sum(&rows,&["work","syncs"]),
        "reads":sum(&rows,&["work","reads"]),
        "read_bytes":sum(&rows,&["work","read_bytes"]),
        "copies":sum(&rows,&["work","copies"]),
        "replay_max":rows.iter().map(|row| row["recovery2"]["replay_positions"].as_u64().unwrap_or(0)).max().unwrap_or(0),
        "replay_cap":model::REPLAY_CAP,
        "replay_positions":sum(&rows,&["work","replay_positions"]),
        "pairs":pairs.len(),
        "audit_reads":sum(&rows,&["audit","reads"]),
        "audit_read_bytes":sum(&rows,&["audit","read_bytes"]),
    });
    let report = json!({
        "schema":"qoredb-splice/recovery/v1",
        "plan_sha256":sha256_hex(crate::PLAN),
        "protocol_sha256":sha256_hex(crate::PROTOCOL),
        "qualification_evidence":false,
        "plan":{
            "bytes":100000,
            "pages":model::PAGES,
            "shapes":["Shift","Scatter"],
            "layouts":["Log","Tree","Image"],
            "cuts":["Prepared","One","Both","Reply"],
            "siblings":[1,8,64],
            "positions":8,
            "needle":"aba",
        },
        "rows":rows,
        "comparisons":comparisons,
        "pairs":pairs,
        "controls":control_report,
        "counts":counts,
        "limits":[
            "generated fixture in one local domain; this is not a representative owner workload or an authorized history",
            "owners are two local directories written by one publisher process on one filesystem; local fsync is not independent media or a second machine",
            "SIGKILL is a real signal to the publisher and first-recovery process groups; no host, device or network loss is exercised",
            "counted bytes and syncs are file payload and call counts, not device latency, energy or billing, and control setup is excluded",
            "the replay screen counts prior, private and target positions separately from the number of edit operations and proof checks",
            "digests bind bytes, statements and intents; they are not signatures, attestations or authorization to deploy",
            "recovery is not sandboxed; it is not given retired paths, the generator or the expected answer, and its code reads none of them",
            "one host only: no partition, repeated reconfiguration, multi-host testing or independent durability claim is made",
        ],
    });
    Ok(report)
}
