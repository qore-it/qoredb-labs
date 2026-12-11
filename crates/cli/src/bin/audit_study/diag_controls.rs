//! Work-validity and negative-control checks for the write diagnostic.

use serde_json::{Value, json};

use super::ORACLE_GUARD;
use super::options::Options;

pub fn controls(
    cells: &[Value],
    options: &Options,
    cleanup_ok: bool,
    comparisons: &[Value],
) -> Vec<Value> {
    let grouped = by_repeat(cells);
    let cells: Vec<&Value> = grouped.iter().flatten().copied().collect();
    let expected_cells = options.repeats as usize * 6;
    let all_present = cells.len() == expected_cells;
    let off_cells: Vec<&Value> = cells
        .iter()
        .copied()
        .filter(|cell| cell["lane"].as_str() == Some("off"))
        .collect();
    let off_coverage = off_cells.len() == options.repeats as usize * 2;
    let oracles = cells
        .iter()
        .all(|cell| cell["oracle_ok"] == Value::Bool(true));
    let bounded = cells
        .iter()
        .all(|cell| cell["bounded"] == Value::Bool(true));
    let eligible = cells
        .iter()
        .all(|cell| cell["eligible"] == Value::Bool(true));
    let no_errors = cells
        .iter()
        .all(|cell| cell["error_count"].as_u64() == Some(0));
    let targets = cells
        .iter()
        .all(|cell| cell["audit"]["target_head"].as_u64() == cell["final_head"].as_u64());
    let consistent = cells.iter().all(|cell| {
        cell["audit"]["audited_through"]
            .as_u64()
            .is_some_and(|through| {
                cell["final_head"]
                    .as_u64()
                    .is_some_and(|head| through <= head)
            })
    });
    let p99 = cells
        .iter()
        .all(|cell| cell["p99_ns"].as_u64().is_some_and(|p99| p99 > 0));
    let digests = grouped.iter().all(|group| {
        let mut digests = group
            .iter()
            .filter_map(|cell| cell["input_digest"].as_str())
            .collect::<Vec<_>>();
        digests.sort_unstable();
        digests.dedup();
        digests.len() <= 1
    });
    let roots = cells
        .iter()
        .all(|cell| cell.get("error").is_some() || cell["root_removed"] == Value::Bool(true));
    let guard = cells.iter().all(|cell| cell["guard"] == ORACLE_GUARD);
    let evidence = cells.iter().all(|cell| {
        cell["evidence"]["enabled"] == Value::Bool(false)
            || cell["evidence"]["integrity_ok"] == Value::Bool(true)
    });
    let stats = cells.iter().all(|cell| {
        cell["client"]["samples_dropped"].as_u64() == Some(0)
            && cell["stats_uncapped"] == Value::Bool(true)
    });
    let timing = cells
        .iter()
        .all(|cell| cell["write_timing_complete"] == Value::Bool(true));
    let raw = cells.iter().all(|cell| {
        cell["raw_telemetry_ok"] == Value::Bool(true)
            && cell["client"]["telemetry"]["raw"]["rows"].as_u64()
                == cell["client"]["telemetry"]["raw"]["expected_rows"].as_u64()
            && cell["client"]["telemetry"]["raw"]["rows"].as_u64() == cell["completed_ops"].as_u64()
    });
    let debt = cells.iter().all(|cell| {
        cell["audit"]["debt_age_valid"] == Value::Bool(true)
            && cell["client"]["telemetry"]["audit_sampling"]["samples"]
                .as_u64()
                .zip(cell["completed_ops"].as_u64())
                .is_some_and(|(samples, completed)| samples >= completed.saturating_add(2))
    });
    let no_audit_lease = cells.iter().all(|cell| {
        if cell["lane"].as_str() == Some("off") {
            cell["audit_lease"].as_str() == Some("none")
                && cell["audit_worker"] == Value::Bool(false)
                && cell["off_control"] == Value::Bool(true)
        } else {
            cell["audit_lease"].as_str() == Some("reader")
                && cell["off_control"] == Value::Bool(false)
        }
    });
    let no_audit_work = off_cells.iter().all(|cell| {
        cell["audit"]["audited_through"].as_u64() == Some(0)
            && cell["audit"]["pages"].as_u64() == Some(0)
            && cell["audit"]["events"].as_u64() == Some(0)
            && cell["audit"]["decoded_bytes"].as_u64() == Some(0)
            && cell["audit"]["service_ns"].as_u64() == Some(0)
            && cell["audit"]["in_flight"] == Value::Bool(false)
    });
    let no_audit_target = off_cells.iter().all(|cell| {
        cell["audit"]["target_present"] == Value::Bool(true)
            && cell["audit"]["target_head"].as_u64() == cell["final_head"].as_u64()
            && cell["audit"]["target"].as_u64() == cell["final_head"].as_u64()
    });
    let no_audit_debt = off_cells.iter().all(|cell| {
        let samples = cell["audit"]["debt_age"]["samples"].as_u64();
        cell["audit"]["debt_age_valid"] == Value::Bool(true)
            && cell["audit"]["debt_age"]["oldest_unverified_sequence"].as_u64() == Some(1)
            && cell["audit"]["debt_age"]["oldest_unverified_age_ns"]
                .as_u64()
                .is_some()
            && samples
                .zip(cell["completed_ops"].as_u64())
                .is_some_and(|(samples, completed)| samples >= completed.saturating_add(2))
    });
    let non_rankable = comparisons.iter().all(|pair| {
        pair["comparable"] == Value::Bool(false) && pair["rankable"] == Value::Bool(false)
    });
    let not_promotable = cells.iter().all(|cell| {
        cell["promotion_eligible"] == Value::Bool(false)
            && cell["maintenance_equivalent"] == Value::Bool(false)
            && cell["rankable"] == Value::Bool(false)
    });
    vec![
        check(
            "all_cells_present",
            all_present,
            "a diagnostic cell disappeared from the matrix",
        ),
        check(
            "both_off_arms_per_repeat",
            off_coverage,
            "the audit-off negative control was not present in both recovery modes",
        ),
        check(
            "all_oracles_pass",
            oracles,
            "a lane-independent post-window oracle failed",
        ),
        check(
            "all_cells_bounded",
            bounded,
            "a cell exceeded its declared caps",
        ),
        check(
            "all_cells_eligible",
            eligible,
            "a cell failed work validity",
        ),
        check(
            "zero_client_or_audit_errors",
            no_errors,
            "a cell recorded an error",
        ),
        check(
            "audit_target_reached_final_head",
            targets,
            "the window-end target is behind the resulting final head",
        ),
        check(
            "audit_progress_within_head",
            consistent,
            "audited_through exceeds the resulting head",
        ),
        check("p99_samples_present", p99, "a cell produced no p99 samples"),
        check(
            "input_digest_matched_within_repeat",
            digests,
            "cells in a repeat did not share one input digest",
        ),
        check(
            "cell_roots_removed_or_reported",
            roots,
            "a measured cell root was not removed",
        ),
        check(
            "oracle_guard_matches",
            guard,
            "a cell did not carry the qoredb-audit-oracle/v1 guard",
        ),
        check(
            "evidence_rows_uncapped",
            evidence,
            "evidence rows were capped, dropped, errored or mismatched attempted operations",
        ),
        check(
            "in_memory_stats_uncapped",
            stats,
            "a latency sample series dropped samples",
        ),
        check(
            "write_timing_complete",
            timing,
            "a successful write lacked writer-acquire or durable-commit timing",
        ),
        check(
            "raw_telemetry_one_row_per_attempt",
            raw,
            "raw telemetry rows did not match attempted operations or carried malformed stamps",
        ),
        check(
            "debt_age_geometry",
            debt,
            "sampled debt was missing, malformed or did not cover every completed operation",
        ),
        check(
            "no_audit_lease_or_worker",
            no_audit_lease,
            "an audit-off arm attached a reader or worker, or another arm was mislabeled",
        ),
        check(
            "no_audit_zero_audit_work",
            no_audit_work,
            "an audit-off arm reported audit pages, events, bytes or service",
        ),
        check(
            "no_audit_target_is_final",
            no_audit_target,
            "an audit-off arm did not retain the final published committed cut",
        ),
        check(
            "no_audit_debt_accounted",
            no_audit_debt,
            "an audit-off arm did not fully sample the unverified target",
        ),
        check(
            "non_rankable_control",
            non_rankable,
            "a write-diagnostic comparison was marked rankable or comparable",
        ),
        check(
            "not_promotion_eligible",
            not_promotable,
            "a write-diagnostic cell was marked promotion-eligible",
        ),
        check(
            "cleanup_identity_scope",
            cleanup_ok,
            "cleanup did not reach the identity-scoped empty state",
        ),
    ]
}

fn by_repeat(cells: &[Value]) -> Vec<Vec<&Value>> {
    let max = cells
        .iter()
        .filter_map(|cell| cell["repeat"].as_u64())
        .max()
        .map_or(0, |repeat| repeat as usize + 1);
    let mut grouped: Vec<Vec<&Value>> = vec![Vec::new(); max];
    for cell in cells {
        if let Some(repeat) = cell["repeat"].as_u64()
            && let Some(group) = grouped.get_mut(repeat as usize)
        {
            group.push(cell);
        }
    }
    grouped
}

fn check(name: &str, ok: bool, detail: &str) -> Value {
    json!({
        "name": name,
        "ok": ok,
        "detail": if ok { Value::Null } else { Value::String(detail.into()) },
    })
}
