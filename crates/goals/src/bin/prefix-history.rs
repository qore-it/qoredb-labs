//! Local shared publication, interrupted and recovered twice.

#[path = "prefix-history/adopt.rs"]
mod adopt;
#[path = "prefix-history/controls.rs"]
mod controls;
#[path = "prefix-history/driver.rs"]
mod driver;
#[path = "prefix-history/feed.rs"]
mod feed;
#[path = "prefix-history/format.rs"]
mod format;
#[path = "prefix-history/frame.rs"]
mod frame;
#[path = "prefix-history/guard.rs"]
mod guard;
#[path = "prefix-history/layout.rs"]
mod layout;
#[path = "prefix-history/model.rs"]
mod model;
#[path = "prefix-history/oracle.rs"]
mod oracle;
#[path = "prefix-history/publish.rs"]
mod publish;
#[path = "prefix-history/recover.rs"]
mod recover;
#[path = "prefix-history/store.rs"]
mod store;

use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::error::Error;
use std::path::Path;

const PLAN: &[u8] = include_bytes!("../../../../docs/research/prefix-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/prefix-protocol.md");
const FROZEN_PLAN_SHA256: &str = "5ba6b9702c462692dd621211b69438aff5b6d606bf0682b3387ab6c193ff246c";

#[derive(serde::Serialize)]
struct HistoryReport {
    schema: &'static str,
    plan_sha256: String,
    protocol_sha256: String,
    qualification_evidence: bool,
    plan: Value,
    cells: usize,
    comparisons: Vec<Value>,
    prefix_identity: Value,
    counts: Value,
    rows: Vec<Value>,
    controls: Value,
    controls_summary: Value,
    limits: Vec<&'static str>,
}

fn plan_checks(plan: &Value) -> Result<(), Box<dyn Error>> {
    let expect = |name: &str, want: Value| -> Result<(), Box<dyn Error>> {
        if plan[name] != want {
            return Err(format!("plan {name} is {}, the protocol says {want}", plan[name]).into());
        }
        Ok(())
    };
    expect("schema", json!("qoredb-prefix/study/v1"))?;
    expect("positions", json!(8))?;
    expect("private_waves", json!(1))?;
    expect("probe_ns", json!(32000))?;
    expect("history", json!(["Solo", "Log", "Image"]))?;
    expect(
        "failures",
        json!(["Prepared", "Minority", "Chosen", "Installed", "Reply"]),
    )?;
    Ok(())
}

fn truthy(row: &Value, key: &str) -> bool {
    row["checks"][key] == json!(true)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [dir] => study(Path::new(dir)),
        [mode, dir, pin] if mode == "publish" => publish::child(Path::new(dir), pin),
        [mode, dir, pin, missing] if mode == "recover" => {
            recover::recover(Path::new(dir), pin, missing.parse()?)
        }
        _ => Err(
            "usage: prefix-history FRESH_DIR | publish DIR CASE_SHA256 | recover DIR CASE_SHA256 MISSING_VOTER"
                .into(),
        ),
    }
}

fn study(out: &Path) -> Result<(), Box<dyn Error>> {
    let plan: Value = serde_json::from_slice(PLAN)?;
    plan_checks(&plan)?;
    let plan_sha256 = sha256_hex(PLAN);
    if plan_sha256 != FROZEN_PLAN_SHA256 {
        return Err("the prefix plan does not match the frozen protocol digest".into());
    }
    let protocol_sha256 = sha256_hex(PROTOCOL);
    store::fresh(out)?;
    let (control_checks, control_summary) = controls::run(out)?;
    if control_summary["all_refusals_held"] != json!(true) {
        return Err("a negative control did not hold".into());
    }

    let mut outcomes = Vec::new();
    for layout in store::Layout::ALL {
        for workload in store::Workload::ALL {
            for stop in store::Stop::ALL {
                outcomes.push(driver::run_case(
                    out,
                    layout,
                    workload,
                    stop,
                    &plan_sha256,
                    &protocol_sha256,
                )?);
            }
        }
    }
    if outcomes.len() != 45 {
        return Err("the trial did not run all 45 cells".into());
    }

    let mut comparisons = Vec::new();
    for layout in store::Layout::ALL {
        let pick = |workload| {
            outcomes
                .iter()
                .find(|outcome| outcome.layout == layout && outcome.workload == workload)
                .expect("every layout/workload pair is present")
        };
        let program = pick(store::Workload::Program);
        let left = pick(store::Workload::Left);
        let right = pick(store::Workload::Right);
        let prefix_equal = program.prefix_sha256 == left.prefix_sha256
            && left.prefix_sha256 == right.prefix_sha256;
        let continuation_distinct = left.continuation_auth != right.continuation_auth
            && program.continuation_auth != left.continuation_auth;
        let cells = outcomes
            .iter()
            .filter(|outcome| outcome.layout == layout)
            .count();
        if program.feed_sha256 != left.feed_sha256
            || !prefix_equal
            || !continuation_distinct
            || program.positions != 8
            || left.positions != 8
            || right.positions != 8
            || cells != 15
        {
            return Err(
                format!("layout {} failed its equivalence comparison", layout.name()).into(),
            );
        }
        comparisons.push(json!({
            "layout": layout.name(),
            "cells": cells,
            "program_equals_left": program.feed_sha256 == left.feed_sha256,
            "protected_prefix_identical": prefix_equal,
            "continuations_distinct": continuation_distinct,
            "positions": program.positions,
        }));
    }
    for workload in store::Workload::ALL {
        let feeds: Vec<&str> = outcomes
            .iter()
            .filter(|outcome| outcome.workload == workload)
            .map(|outcome| outcome.feed_sha256.as_str())
            .collect();
        if feeds.iter().any(|feed| *feed != feeds[0]) {
            return Err(format!("{} differs across layouts", workload.name()).into());
        }
    }

    let rows: Vec<Value> = outcomes.iter().map(|outcome| outcome.row.clone()).collect();
    for layout in store::Layout::ALL {
        for stop in store::Stop::ALL {
            let mut pair = rows.iter().filter(|r| {
                r["layout"] == layout.name()
                    && r["stop"] == stop.name()
                    && r["client"]["external"] == true
            });
            let a = pair.next().ok_or("no left history")?;
            let b = pair.next().ok_or("no right history")?;
            if a["case_sha256"] != b["case_sha256"]
                || a["client"]["staged_scan"] != b["client"]["staged_scan"]
                || a["client"]["release"] != b["client"]["release"]
                || a["client"]["choice_staged_before_ack"] != false
                || a["recovered"]["feed_sha256"] == b["recovered"]["feed_sha256"]
            {
                return Err("client choice leaked or equal inputs failed to fork".into());
            }
        }
        for workload in store::Workload::ALL {
            let mut pair = rows.iter().filter(|r| {
                r["layout"] == layout.name()
                    && r["workload"] == workload.name()
                    && (r["stop"] == "Minority" || r["stop"] == "Chosen")
            });
            let a = &pair.next().ok_or("no minority")?["takeover"]["first"]["adoption"];
            let b = &pair.next().ok_or("no majority")?["takeover"]["first"]["adoption"];
            if a != b || a["positions"] == 0 {
                return Err("wrong ambiguous recovery".into());
            }
        }
    }
    let prefix_states: std::collections::BTreeSet<&str> = rows
        .iter()
        .map(|row| {
            row["prefix"]["protected_state_sha256"]
                .as_str()
                .unwrap_or_default()
        })
        .collect();
    if prefix_states.len() != 1 {
        return Err("the protected prefix state differs between cells".into());
    }
    let complete = rows.iter().all(|row| {
        truthy(row, "exact_retry")
            && truthy(row, "no_partial_exposure")
            && truthy(row, "previous_position_public")
            && truthy(row, "second_takeover_ok")
            && truthy(row, "installation_matched")
            && truthy(row, "replay_bounded")
            && truthy(row, "positions_capped")
            && truthy(row, "base_stable")
            && truthy(row, "minority_not_authority")
            && truthy(row, "premature_refused")
            && truthy(row, "stale_votes_rejected")
            && truthy(row, "generator_free_recovery")
            && truthy(row, "independent_scan")
    });
    if !complete {
        return Err("at least one cell failed an operating check".into());
    }

    let sum = |key: &str| -> u64 {
        rows.iter()
            .map(|row| row["work"][key].as_u64().unwrap_or(0))
            .sum()
    };
    let reply_sha256 = outcomes[0].reply_sha256.clone();
    let reply_equal_program_left = outcomes
        .iter()
        .filter(|outcome| outcome.workload == store::Workload::Program)
        .all(|program| {
            outcomes
                .iter()
                .filter(|left| left.workload == store::Workload::Left)
                .all(|left| program.reply_sha256 == left.reply_sha256)
        });
    let reply_right_distinct = outcomes
        .iter()
        .filter(|outcome| outcome.workload == store::Workload::Right)
        .all(|right| {
            outcomes
                .iter()
                .filter(|left| left.workload == store::Workload::Left)
                .all(|left| right.reply_sha256 != left.reply_sha256)
        });
    if !reply_equal_program_left || !reply_right_distinct {
        return Err("replies do not match the workload equivalence".into());
    }
    let plan_echo = json!({
        "positions": plan["positions"],
        "private_waves": plan["private_waves"],
        "modes": plan["modes"],
        "storage": plan["storage"],
        "retained_pb": plan["retained_pb"],
        "history": plan["history"],
        "failures": plan["failures"],
    });
    let prefix_identity = json!({
        "protected_prefix_sha256": outcomes[0].prefix_sha256,
        "protected_prefix_state_sha256": model::protected_prefix().state_sha256(),
        "program_left_equal": true,
        "left_right_prefix_identical": true,
        "left_right_continuations_distinct": outcomes
            .iter()
            .filter(|outcome| outcome.workload == store::Workload::Left)
            .all(|left| outcomes.iter().filter(|right| right.workload == store::Workload::Right).all(|right| left.continuation_auth != right.continuation_auth)),
    });
    let counts = json!({
        "cells": rows.len(),
        "publication_bytes": sum("publication_bytes"),
        "frame_bytes": sum("frame_bytes"),
        "install_bytes": sum("install_bytes"),
        "manifest_bytes": sum("manifest_bytes"),
        "candidate_bytes": sum("candidate_bytes"),
        "discarded_private_bytes": sum("discarded_private_bytes"),
        "discarded_private_positions": sum("discarded_private_positions"),
        "private_read_bytes": sum("private_read_bytes"),
        "journal_bytes": sum("journal_bytes"),
        "repair_bytes": sum("repair_bytes"),
        "syncs": sum("syncs"),
        "writes": sum("writes"),
        "source_reads": sum("source_reads"),
        "replay_positions": sum("replay_total"),
        "replay_cap_per_takeover": model::REPLAY_CAP,
        "replay_per_cell_max": rows.iter().map(|row| row["work"]["replay_positions"].as_u64().unwrap_or(0)).max().unwrap_or(0),
        "votes": rows.iter().map(|row| row["votes"]["at_cut"].as_u64().unwrap_or(0) + row["votes"]["published_by_takeover"].as_u64().unwrap_or(0) + row["votes"]["repair"].as_u64().unwrap_or(0)).sum::<u64>(),
        "reply_equal_program_left": reply_equal_program_left,
        "reply_right_distinct": reply_right_distinct,
        "reply_sha256": reply_sha256,
    });
    let report = HistoryReport {
        schema: "qoredb-prefix/history/v1",
        plan_sha256,
        protocol_sha256,
        qualification_evidence: false,
        plan: plan_echo,
        cells: rows.len(),
        comparisons,
        prefix_identity,
        counts,
        rows,
        controls: control_checks,
        controls_summary: control_summary,
        limits: vec![
            "generated fixture in one local domain; not an owner workload or authorized history",
            "three local voter identities on one filesystem; local fsync is not remote or independent-media durability",
            "keyed digests bind submitted intents and distinguish unknown submitters; they are not signatures, attestations or authorization to deploy",
            "counted bytes and fsyncs are file payload and call counts, not device latency, energy, billing or repair cost",
            "no multi-host partition, repeated reconfiguration or adversarial consensus is exercised",
            "provisional candidates and expected-history files are evidence only; votes plus installation remain the sole authority",
        ],
    };
    let bytes = serde_json::to_vec(&report)?;
    store::put(&out.join("report.json"), &bytes)?;
    println!("{}", String::from_utf8(bytes)?);
    Ok(())
}
