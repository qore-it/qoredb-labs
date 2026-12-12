//! Controlled sync-load diagnostic: four off-audit cells with load off/on.
//!
//! Both load arms use `LaneKind::Off` and the same post-window oracle. The only
//! difference is whether the separate sidecar writer is admitted. The report is
//! `qoredb-sync-load-study/v1`, non-rankable and never promotion-eligible.

use std::collections::BTreeMap;
use std::io::Write;

use qoredb::RecoveryMode;
use serde_json::{Value, json};

use super::load::{LoadArm, LoadPlan};
use super::options::{Options, ROOT_BUDGET_NOTE};
use super::runner::{self, CellOutcome, CellSpec};
use super::sync_load_controls::controls;
use super::workspace::Workspace;
use super::{
    CLAIM, LaneKind, OPS_PER_CYCLE, Result, SYNC_LOAD_FILE_BYTES, SYNC_LOAD_INTERVAL_US,
    SYNC_LOAD_MAX_OFFERS, SYNC_LOAD_OP_BYTES, SYNC_LOAD_SCHEMA, mode_name,
};

const CELLS: [(RecoveryMode, LoadArm); 4] = [
    (RecoveryMode::Scan, LoadArm::Off),
    (RecoveryMode::Scan, LoadArm::On),
    (RecoveryMode::AllocatorSnapshot, LoadArm::Off),
    (RecoveryMode::AllocatorSnapshot, LoadArm::On),
];

pub fn cell_name(mode: RecoveryMode, arm: LoadArm) -> String {
    format!("{}_load_{}", mode_name(mode), arm.name())
}

pub fn order(repeat: u32) -> Vec<usize> {
    let shift = (repeat as usize) % CELLS.len();
    (0..CELLS.len())
        .map(|index| (index + shift) % CELLS.len())
        .collect()
}

pub fn run(options: &Options, out: &mut dyn Write) -> Result<bool> {
    let mut workspace = Workspace::create(&options.base, "sync-load")?;
    let fixture = options.fixture()?;
    let input_digest = fixture.input_digest()?;
    let plan = LoadPlan::for_window(options.window_span_ns());
    let mut cells = Vec::with_capacity(options.repeats as usize * 4);
    let mut repeats = Vec::with_capacity(options.repeats as usize);
    let mut comparisons = Vec::new();
    for repeat in 0..options.repeats {
        let mut launch_order = Vec::new();
        let mut by_name: BTreeMap<String, CellOutcome> = BTreeMap::new();
        for (launch_index, index) in order(repeat).into_iter().enumerate() {
            let (mode, arm) = CELLS[index];
            let name = cell_name(mode, arm);
            let spec = CellSpec {
                mode,
                lane: LaneKind::Off,
                repeat,
                launch_index,
                label: name.clone(),
                load: Some(arm),
            };
            let mut outcome = runner::run(&mut workspace, options, &fixture, &input_digest, &spec);
            if let Some(object) = outcome.value.as_object_mut() {
                object.insert("promotion_eligible".into(), json!(false));
                object.insert("maintenance_equivalent".into(), json!(false));
                object.insert("rankable".into(), json!(false));
            }
            launch_order.push(name.clone());
            by_name.insert(name, outcome);
        }
        for name in &launch_order {
            if let Some(outcome) = by_name.get(name) {
                cells.push(outcome.value.clone());
            }
        }
        let pairs = compare_repeat(repeat, &by_name);
        comparisons.extend(pairs.iter().cloned());
        repeats.push(json!({
            "repeat": repeat,
            "launch_order": launch_order,
            "non_rankable": true,
            "comparisons": pairs,
        }));
    }

    let (cleanup, cleanup_ok) = cleanup_report(&workspace, options);
    let controls = controls(&cells, options, cleanup_ok, &comparisons, plan);
    let ok = controls
        .iter()
        .all(|check| check["ok"] == Value::Bool(true));
    let report = json!({
        "schema": SYNC_LOAD_SCHEMA,
        "claim": CLAIM,
        "ok": ok,
        "promotion_eligible": false,
        "maintenance_equivalent": false,
        "rankable": false,
        "gate": {
            "production_gate_admissible": false,
            "reason": "sync-load diagnostic: load contrast is not a maintenance or promotion comparison; this schema is not a production gate input",
        },
        "diagnostic": {
            "kind": "controlled_sync_load",
            "load_arms": ["off", "on"],
            "audit_lane": "off",
            "controlled_variable": "separate 64 MiB sidecar writer with fdatasync per 256 KiB write",
            "shared_sidecar": "both arms prepare and sync the same owned pre-sized file outside the measured window",
            "shared_host": true,
            "dedicated_device": false,
            "raw_device_access": false,
            "non_promotion": "load contrast only; no p99 ranking, no maintenance equivalence and no production promotion",
            "edge_uncertainty": "window SystemTime stamps are coarse; load prep finishes before window.start_unix_ns and load slots use the same monotonic window epoch",
        },
        "config": {
            "sync_load_diagnostic": true,
            "write_diagnostic": false,
            "initial_transactions": options.initial_transactions,
            "offered_cycles": options.cycles,
            "ops_per_cycle": OPS_PER_CYCLE,
            "audit_rows": options.audit_rows,
            "audit_interval_us": options.audit_interval_us,
            "payload_bytes": options.payload_bytes,
            "initial_bytes": fixture.initial_bytes(),
            "entities": options.entities,
            "paced_interval_us": options.paced_interval_us,
            "seed": options.seed,
            "repeats": options.repeats,
            "max_wall_ms": options.max_wall_ms,
            "window_span_ns": options.window_span_ns(),
            "max_write_bytes": options.max_write_bytes,
            "max_client_ops": options.max_client_ops,
            "max_evidence_bytes": options.max_evidence_bytes,
            "cache_bytes": options.cache_bytes,
            "evidence": options.evidence,
            "base": options.base.display().to_string(),
            "input_digest": input_digest,
            "sidecar_file_bytes": SYNC_LOAD_FILE_BYTES,
            "sidecar_op_bytes": SYNC_LOAD_OP_BYTES,
            "sidecar_interval_us": SYNC_LOAD_INTERVAL_US,
            "sidecar_max_offers": SYNC_LOAD_MAX_OFFERS,
            "planned_offers": plan.planned_offers,
            "planned_bytes": plan.planned_bytes,
            "expected_cells": options.repeats as usize * 4,
            "deadline_arithmetic": format!(
                "plan span {} ns = {} offered ops * {} us; load plan {} offers * {} bytes capped at {} offers",
                options.window_span_ns(),
                options.offered_ops(),
                options.paced_interval_us,
                plan.planned_offers,
                SYNC_LOAD_OP_BYTES,
                SYNC_LOAD_MAX_OFFERS
            ),
        },
        "cells": cells,
        "repeats": repeats,
        "comparisons": comparisons,
        "controls": controls,
        "method": {
            "foreground": "one process owns one writable Store and offers the same fixed write/point/range/feed cycle at wall-clock offer instants.",
            "audit_lane": "both arms use an audit-off cursor: no AuditReader, page or worker in the measured window; the same post-window lane-independent oracle runs after measurement.",
            "load_off": "no sidecar writer is started; the prepared sidecar identity is retained and actual load counters are zero.",
            "load_on": "one separate thread starts on absolute 8 ms offer slots from the measured epoch, overwrites one 256 KiB block in the fixed file ring, and sync_data on each. Slots missed by more than one interval are skipped rather than caught up.",
            "load_horizon": "admission stops on the nominal window span or an earlier foreground terminal; an in-flight sync is allowed to finish but completion after the horizon is reported separately and never credited.",
            "window_end": "foreground_terminal_ns is captured before joining the sidecar writer. The load receipt counts to the nominal offer horizon; the trace projection credits no work after the earlier cutoff. Audit-off snapshot, evidence flush and oracle follow the measurement.",
            "p99": "p99 is recorded descriptively but never ranked.",
            "telemetry": "raw rows preserve offer/product/audit-sample monotonic stamps and write phase-to-receipt joins; no payload is recorded.",
            "oracle": "the same lane-independent post-window oracle runs for every arm and is not credited to the measured window.",
            "counterbalance": "the four-cell launch order rotates by repeat modulo 4; the observed order is recorded.",
            "non_promotion": "the report is non-rankable and not promotion-eligible; shared-host observations do not prove dedicated-device behaviour.",
        },
        "environment": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "cache_control": "uncontrolled",
            "note": "shared host and filesystem; no dedicated-device or raw-device proof. Timings are descriptive observations.",
        },
        "limits": {
            "per_phase_wall_ms": options.max_wall_ms,
            "max_client_ops": options.max_client_ops,
            "max_write_bytes": options.max_write_bytes,
            "max_evidence_bytes": options.max_evidence_bytes,
            "sidecar_bytes": SYNC_LOAD_FILE_BYTES,
            "estimated_peak_bytes": options.estimated_peak_bytes(),
            "estimated_peak_bytes_with_sidecar": options
                .estimated_peak_bytes()
                .saturating_add(SYNC_LOAD_FILE_BYTES),
            "estimated_peak_note": "arithmetic study bound over history, cache, sidecar and fixed overhead; not physical disk use or device bytes",
            "disk": ROOT_BUDGET_NOTE,
            "cleanup_scope": "only roots, evidence files, sidecars and the workspace captured by this invocation",
        },
        "not_measured": [
            "dedicated-device or raw-device behaviour",
            "device-level I/O bytes and cgroup io counters",
            "production latency, throughput SLO or multi-PB capacity",
            "audit maintenance equivalence or any production promotion",
        ],
        "not_an_slo": true,
        "baseline": "synthetic bounded sync-load diagnostic; not a device, SLO, production, maintenance or multi-PB claim",
        "cleanup": cleanup,
    });
    write_report(options, out, &report)?;
    Ok(ok)
}

fn compare_repeat(repeat: u32, cells: &BTreeMap<String, CellOutcome>) -> Vec<Value> {
    let mut pairs = Vec::new();
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        let off = cell_name(mode, LoadArm::Off);
        let on = cell_name(mode, LoadArm::On);
        let off_p99 = cells.get(&off).and_then(|cell| cell.p99_ns);
        let on_p99 = cells.get(&on).and_then(|cell| cell.p99_ns);
        pairs.push(json!({
            "name": format!("{}_load_off_vs_on", mode_name(mode)),
            "repeat": repeat,
            "comparable": false,
            "rankable": false,
            "left": off,
            "right": on,
            "left_p99_ns": off_p99,
            "right_p99_ns": on_p99,
            "control": "sync_load",
            "withheld_reason": "sync-load diagnostic: p99 is not ranked and load contrast is not maintenance equivalence",
        }));
    }
    pairs
}

fn cleanup_report(workspace: &Workspace, options: &Options) -> (Value, bool) {
    if options.cleanup {
        let report = workspace.cleanup();
        let ok = report.refused.is_none();
        (
            json!({
                "requested": true,
                "removed_roots": report.removed_roots,
                "removed_files": report.removed_files,
                "workspace_removed": report.workspace_removed,
                "preserved": report.preserved,
                "refused": report.refused,
            }),
            ok,
        )
    } else {
        (
            json!({
                "requested": false,
                "reason": "evidence and sidecar files retained; measured cell roots were removed as each cell completed. Pass --cleanup to remove only identities created by this invocation.",
            }),
            true,
        )
    }
}

fn write_report(options: &Options, out: &mut dyn Write, report: &Value) -> Result<()> {
    if options.pretty {
        let text = serde_json::to_string_pretty(report)
            .map_err(|error| format!("encode report: {error}"))?;
        writeln!(out, "{text}").map_err(|error| error.to_string())?;
    } else {
        serde_json::to_writer(&mut *out, report)
            .map_err(|error| format!("encode report: {error}"))?;
        writeln!(out).map_err(|error| error.to_string())?;
    }
    out.flush().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(order: &[usize]) -> Vec<String> {
        order
            .iter()
            .map(|index| {
                let (mode, arm) = CELLS[*index];
                cell_name(mode, arm)
            })
            .collect()
    }

    #[test]
    fn counterbalance_rotates_four_cells() {
        assert_eq!(
            names(&order(0)),
            [
                "scan_load_off",
                "scan_load_on",
                "allocator_snapshot_load_off",
                "allocator_snapshot_load_on",
            ]
        );
        assert_eq!(
            names(&order(1)),
            [
                "scan_load_on",
                "allocator_snapshot_load_off",
                "allocator_snapshot_load_on",
                "scan_load_off",
            ]
        );
        assert_eq!(
            names(&order(2)),
            [
                "allocator_snapshot_load_off",
                "allocator_snapshot_load_on",
                "scan_load_off",
                "scan_load_on",
            ]
        );
        assert_eq!(
            names(&order(3)),
            [
                "allocator_snapshot_load_on",
                "scan_load_off",
                "scan_load_on",
                "allocator_snapshot_load_off",
            ]
        );
        assert_eq!(names(&order(4)), names(&order(0)));
    }
}
