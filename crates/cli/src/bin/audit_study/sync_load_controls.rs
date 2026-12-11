//! Work, oracle and controlled-load checks for the sync-load diagnostic.

use serde_json::{Value, json};

use super::load::LoadPlan;
use super::options::Options;
use super::{ORACLE_GUARD, SYNC_LOAD_FILE_BYTES, SYNC_LOAD_INTERVAL_US, SYNC_LOAD_OP_BYTES};

pub fn controls(
    cells: &[Value],
    options: &Options,
    cleanup_ok: bool,
    comparisons: &[Value],
    plan: LoadPlan,
) -> Vec<Value> {
    let expected = options.repeats as usize * 4;
    let all_present = cells.len() == expected;
    let (unique_names, arms_covered) = matrix_identity(cells, options.repeats);
    let lanes_off = cells
        .iter()
        .all(|cell| cell["lane"].as_str() == Some("off") && cell["audit_lease"] == "none");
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
    let p99 = cells
        .iter()
        .all(|cell| cell["p99_ns"].as_u64().is_some_and(|p99| p99 > 0));
    let digests = by_repeat(cells).iter().all(|group| {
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
    let load_fields = cells.iter().all(|cell| {
        let load = &cell["load"];
        load["prepared_file_bytes"].as_u64() == Some(SYNC_LOAD_FILE_BYTES)
            && load["op_bytes"].as_u64() == Some(SYNC_LOAD_OP_BYTES)
            && load["interval_us"].as_u64() == Some(SYNC_LOAD_INTERVAL_US)
            && load["planned"].as_u64() == Some(plan.planned_offers)
            && load["file"].as_str().is_some_and(|path| !path.is_empty())
            && load.get("error").is_some()
    });
    let load_prep = cells.iter().all(|cell| {
        cell["load"]["initialization"]["outside_window"] == Value::Bool(true)
            && cell["load"]["initialization"]["prepared_before_window"] == Value::Bool(true)
            && cell["load"]["initialization"]["file_bytes"].as_u64() == Some(SYNC_LOAD_FILE_BYTES)
            && cell["load"]["initialization"]["op_bytes"].as_u64() == Some(SYNC_LOAD_OP_BYTES)
            && cell["load"]["initialization"]["prepared_unix_ns"]
                .as_u64()
                .zip(cell["load"]["window_start_unix_ns"].as_u64())
                .is_some_and(|(prepared, window)| prepared <= window)
            && cell["load"]["edge_uncertainty_ns"].as_u64().is_some()
    });
    let off_zero = cells
        .iter()
        .filter(|cell| cell["load_arm"].as_str() == Some("off"))
        .all(|cell| {
            let load = &cell["load"];
            load["enabled"] == Value::Bool(false)
                && load["thread"] == Value::Bool(false)
                && load["started_in_window"].as_u64() == Some(0)
                && load["completed_in_window"].as_u64() == Some(0)
                && load["completed_payload_bytes"].as_u64() == Some(0)
                && load["started"].as_u64() == Some(0)
                && load["skipped"].as_u64() == Some(0)
                && load["lost"].as_u64() == Some(0)
                && load["sync_ns"]["count"].as_u64() == Some(0)
                && load["accounting_ok"] == Value::Bool(true)
                && load["error"].is_null()
        });
    let on_accounts = cells
        .iter()
        .filter(|cell| cell["load_arm"].as_str() == Some("on"))
        .all(|cell| {
            let load = &cell["load"];
            let planned = load["planned"].as_u64().unwrap_or(0);
            let started = load["started"].as_u64().unwrap_or(0);
            let skipped = load["skipped"].as_u64().unwrap_or(0);
            let lost = load["lost"].as_u64().unwrap_or(0);
            let before = load["completed_before_window"].as_u64().unwrap_or(0);
            let after = load["completed_after_window"].as_u64().unwrap_or(0);
            let failed = load["failed"].as_u64().unwrap_or(0);
            let payload = load["completed_payload_bytes"].as_u64();
            load["enabled"] == Value::Bool(true)
                && load["thread"] == Value::Bool(true)
                && load["accounting_ok"] == Value::Bool(true)
                && started.saturating_add(skipped).saturating_add(lost) == planned
                && before.saturating_add(after).saturating_add(failed) == started
                && payload == Some(before.saturating_mul(SYNC_LOAD_OP_BYTES))
                && load["started_in_window"].as_u64() == Some(started)
                && load["sync_ns"]["count"].as_u64() == Some(before + after)
                && load["error"].is_null()
        });
    let start_horizon = cells
        .iter()
        .filter(|cell| cell["load_arm"].as_str() == Some("on"))
        .all(|cell| {
            let load = &cell["load"];
            let started = load["started"].as_u64().unwrap_or(0);
            let first = load["start_first_ns"].as_u64();
            let last = load["start_last_ns"].as_u64();
            let horizon = load["plan"]["horizon_ns"].as_u64().unwrap_or(0);
            if started == 0 {
                return first.is_none() && last.is_none();
            }
            first.is_some_and(|ns| ns < horizon) && last.is_some_and(|ns| ns < horizon)
        });
    let completions_split = cells
        .iter()
        .filter(|cell| cell["load_arm"].as_str() == Some("on"))
        .all(|cell| {
            let load = &cell["load"];
            let before = load["completed_in_window"].as_u64().unwrap_or(0);
            let after = load["completed_after_window"].as_u64().unwrap_or(0);
            let started = load["started_in_window"].as_u64().unwrap_or(0);
            before <= started
                && load["completed_after_window_bytes"].as_u64()
                    == Some(after.saturating_mul(SYNC_LOAD_OP_BYTES))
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
            "a sync-load cell disappeared from the matrix",
        ),
        check(
            "unique_cell_names",
            unique_names,
            "sync-load cell identities were missing or duplicated within a repeat",
        ),
        check(
            "both_load_arms_per_repeat",
            arms_covered,
            "both load arms were not present in both recovery modes",
        ),
        check(
            "all_audit_off",
            lanes_off,
            "a sync-load cell was not an audit-off lane",
        ),
        check(
            "all_oracles_pass",
            oracles,
            "a lane-independent post-window oracle failed",
        ),
        check(
            "all_cells_bounded",
            bounded,
            "a cell exceeded its declared caps or load accounting",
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
            "load_fields_share_plan",
            load_fields,
            "load canonical fields, file identity or planned geometry were missing",
        ),
        check(
            "load_prep_before_window",
            load_prep,
            "sidecar preparation was not outside and before the measured window",
        ),
        check(
            "load_off_is_zero",
            off_zero,
            "an off arm performed sidecar work or failed accounting",
        ),
        check(
            "load_on_accounts",
            on_accounts,
            "an on arm did not account starts, skips, losses or in-window completions",
        ),
        check(
            "load_starts_within_horizon",
            start_horizon,
            "an on arm started outside its offer horizon",
        ),
        check(
            "load_completions_split",
            completions_split,
            "in-window and after-horizon completions were not split correctly",
        ),
        check(
            "non_rankable_control",
            non_rankable,
            "a sync-load comparison was marked rankable or comparable",
        ),
        check(
            "not_promotion_eligible",
            not_promotable,
            "a sync-load cell was marked promotion-eligible or equivalent maintenance",
        ),
        check(
            "cleanup_identity_scope",
            cleanup_ok,
            "cleanup did not reach the identity-scoped empty state",
        ),
    ]
}

fn matrix_identity(cells: &[Value], repeats: u32) -> (bool, bool) {
    let keys: std::collections::BTreeSet<_> = cells
        .iter()
        .filter_map(|cell| {
            let repeat = cell["repeat"].as_u64()?;
            let name = cell["cell"].as_str()?;
            (repeat < u64::from(repeats)).then_some((repeat, name))
        })
        .collect();
    let unique = keys.len() == cells.len() && keys.len() == repeats as usize * 4;
    let covered = (0..u64::from(repeats)).all(|repeat| {
        [
            "scan_load_off",
            "scan_load_on",
            "allocator_snapshot_load_off",
            "allocator_snapshot_load_on",
        ]
        .iter()
        .all(|name| keys.contains(&(repeat, *name)))
    }) && cells.iter().all(|cell| {
        let Some(mode) = cell["recovery_mode"].as_str() else {
            return false;
        };
        let Some(arm) = cell["load_arm"].as_str() else {
            return false;
        };
        cell["cell"]
            .as_str()
            .is_some_and(|name| name == format!("{mode}_load_{arm}"))
    });
    (unique, covered)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_arm_names_are_valid_in_different_repeats() {
        let mut cells = Vec::new();
        for repeat in 0..2 {
            for mode in ["scan", "allocator_snapshot"] {
                for arm in ["off", "on"] {
                    cells.push(json!({
                        "repeat": repeat, "cell": format!("{mode}_load_{arm}"),
                        "recovery_mode": mode, "load_arm": arm
                    }));
                }
            }
        }
        assert_eq!(matrix_identity(&cells, 2), (true, true));
        cells[4] = cells[0].clone();
        assert_eq!(matrix_identity(&cells, 2), (false, false));
    }
}
