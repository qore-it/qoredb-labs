//! 30-cell matrix, paired survivor checks and the one-line report.

use crate::controls;
use crate::model::{self, Cut, Layout, Shape};
use crate::runner::{self, CaseOutcome};
use crate::store::{self, Result};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::path::Path;

fn truthy(row: &Value, key: &str) -> bool {
    row["checks"][key] == json!(true)
}

fn sum(rows: &[Value], key: &str) -> u64 {
    rows.iter()
        .map(|row| row["work"][key].as_u64().unwrap_or(0))
        .sum()
}

pub fn study(out: &Path) -> Result<()> {
    let plan: Value = serde_json::from_slice(crate::PLAN)?;
    crate::plan_checks(&plan)?;
    let plan_sha256 = sha256_hex(crate::PLAN);
    if plan_sha256 != crate::FROZEN_PLAN_SHA256 {
        return Err("the ingress plan does not match the frozen digest".into());
    }
    let protocol_sha256 = sha256_hex(crate::PROTOCOL);
    store::fresh(out)?;
    for name in ["cases", "retired", "controls"] {
        store::ensure_dir(&out.join(name))?;
    }
    let control_report = controls::run(out)?;
    if control_report["all_held"] != json!(true) {
        return Err("a negative control did not hold".into());
    }

    let mut outcomes: Vec<CaseOutcome> = Vec::new();
    for (index, (layout, cut, shape)) in runner::matrix().into_iter().enumerate() {
        let outcome = runner::run_case(
            out,
            index,
            layout,
            cut,
            shape,
            &plan_sha256,
            &protocol_sha256,
        )?;
        outcomes.push(outcome);
    }
    let report = assemble(outcomes, control_report)?;
    let bytes = serde_json::to_vec(&report)?;
    store::put(&out.join("report.json"), &bytes)?;
    println!("{}", String::from_utf8(bytes)?);
    Ok(())
}

pub fn assemble(outcomes: Vec<CaseOutcome>, control_report: Value) -> Result<Value> {
    let plan: Value = serde_json::from_slice(crate::PLAN)?;
    let plan_sha256 = sha256_hex(crate::PLAN);
    let protocol_sha256 = sha256_hex(crate::PROTOCOL);
    let rows: Vec<_> = outcomes.iter().map(|item| item.row.clone()).collect();
    if rows.len() != 30 {
        return Err("the trial did not run all 30 cells".into());
    }

    let mut comparisons = Vec::new();
    for layout in Layout::ALL {
        for shape in Shape::ALL {
            let pick = |cut: Cut| {
                outcomes
                    .iter()
                    .find(|item| {
                        item.row["layout"] == layout.name()
                            && item.row["cut"] == cut.name()
                            && item.row["shape"] == shape.name()
                    })
                    .expect("each layout/cut/shape cell exists")
            };
            let one = pick(Cut::One);
            let both = pick(Cut::Both);
            let paired = one.survivor == both.survivor
                && one.row["recovery1"]["protected_sha256"]
                    == both.row["recovery1"]["protected_sha256"];
            if !paired {
                return Err(format!(
                    "one and both survivors are distinguishable for {}/{}",
                    layout.name(),
                    shape.name()
                )
                .into());
            }
            comparisons.push(json!({
                "layout":layout.name(),"shape":shape.name(),
                "one_both_survivor_identical":paired,
                "survivor_sha256":one.survivor,
                "one_both_protected_identical":one.row["recovery1"]["protected_sha256"] == both.row["recovery1"]["protected_sha256"],
                "one_both_answer_identical":one.row["recovery2"]["answer_sha256"] == both.row["recovery2"]["answer_sha256"],
            }));
        }
    }
    for cut in Cut::ALL {
        for shape in Shape::ALL {
            let picked: Vec<&CaseOutcome> = outcomes
                .iter()
                .filter(|item| item.row["cut"] == cut.name() && item.row["shape"] == shape.name())
                .collect();
            if picked.len() != 3 {
                return Err("a cut/shape row is missing a layout".into());
            }
            let decided = cut == Cut::One || cut == Cut::Both || cut == Cut::Reply;
            let verdicts_equal = picked.iter().all(|item| {
                item.row["recovery2"]["verdict"] == picked[0].row["recovery2"]["verdict"]
            });
            let answers_equal = picked.iter().all(|item| {
                item.row["recovery2"]["answer_sha256"]
                    == picked[0].row["recovery2"]["answer_sha256"]
            });
            let counts_equal = picked.iter().all(|item| {
                item.row["scan"]["answer"]["count"] == picked[0].row["scan"]["answer"]["count"]
            });
            if !verdicts_equal || !counts_equal || (decided && !answers_equal) {
                return Err(format!("layouts disagree on {}/{}", cut.name(), shape.name()).into());
            }
            if (cut == Cut::Assembly || cut == Cut::Ready)
                && picked
                    .iter()
                    .any(|item| item.row["recovery2"]["verdict"] != "Unknown")
            {
                return Err("a pre-vote cut published".into());
            }
        }
    }

    let complete = rows.iter().all(|row| {
        truthy(row, "independent_scan")
            && truthy(row, "scan_matches_generator")
            && truthy(row, "missing_not_miss")
            && truthy(row, "seam_only")
            && truthy(row, "empty_complete")
            && truthy(row, "previous_ack_preserved")
            && truthy(row, "replay_bounded")
            && truthy(row, "single_survivor_not_authorization")
            && truthy(row, "reprotected_before_release")
            && truthy(row, "no_invented_publication")
            && truthy(row, "b_not_rejection")
            && truthy(row, "stop_labels_hidden")
            && truthy(row, "generator_free")
            && truthy(row, "originals_inaccessible")
    });
    if !complete {
        return Err("at least one cell failed an operating check".into());
    }

    let counts = json!({
        "cells":rows.len(),
        "layouts":3,"cuts":5,"shapes":2,"owners":2,"k":model::K,
        "decided":rows.iter().filter(|row| row["recovery2"]["verdict"] == "Decided").count(),
        "unknown":rows.iter().filter(|row| row["recovery2"]["verdict"] == "Unknown").count(),
        "writes":sum(&rows,"writes"),
        "bytes":sum(&rows,"bytes"),
        "syncs":sum(&rows,"syncs"),
        "reads":sum(&rows,"reads"),
        "read_bytes":sum(&rows,"read_bytes"),
        "packets":sum(&rows,"packets"),
        "copies":sum(&rows,"copies"),
        "replay_positions":sum(&rows,"replay_positions"),
        "replay_max":rows.iter().map(|row| row["recovery2"]["replay_positions"].as_u64().unwrap_or(0)).max().unwrap_or(0),
        "replay_cap":model::REPLAY_CAP,
        "seam_matches":7,
        "empty_matches":0,
        "survivor_pairs_identical":comparisons.len(),
    });
    let report = json!({
        "schema":"qoredb-ingress/recovery/v1",
        "plan_sha256":plan_sha256,
        "protocol_sha256":protocol_sha256,
        "qualification_evidence":false,
        "plan":{
            "recovery_arms":plan["recovery_arms"],
            "cuts":plan["cuts"],
            "owners":plan["owners"],
            "needle":plan["needle"],
            "positions":plan["positions"],
        },
        "rows":rows,
        "comparisons":comparisons,
        "controls":control_report,
        "counts":counts,
        "limits":[
            "generated fixture in one local domain; not an owner workload or authorized history",
            "three sites are local directories and processes on one filesystem; local fsync is not remote or independent-media durability",
            "removing owner B or A is a directory removal on one host, not a partition or an independent machine loss",
            "digests bind bytes, actors and intents; they are not signatures, attestations or authorization to deploy",
            "counted bytes and syncs are file payload and call counts, not device latency, energy or billing",
            "the recovery process is not sandboxed; it is simply not given retired paths, the generator or the expected answer",
            "no multi-host partition, repeated reconfiguration or adversarial consensus is exercised",
        ],
    });
    Ok(report)
}
