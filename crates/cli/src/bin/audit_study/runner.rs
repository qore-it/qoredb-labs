//! Cell setup, seeding, measured drive, end-of-window audit snapshot, stop and
//! lane-independent report assembly.

use std::time::{Duration, Instant};

use qoredb::{AuditBudget, PageLimits, RecoveryMode, Store, StoreOptions};
use serde_json::{Value, json};

use super::client::Client;
use super::evidence::Evidence;
use super::fixture::Fixture;
use super::lane::{Lane, Progress};
use super::options::Options;
use super::oracle;
use super::workspace::{self, Workspace};
use super::{
    LaneKind, OPS_PER_CYCLE, Result, cell_name, elapsed_ns, lane_name, mode_name,
    unix_minus_monotonic, unix_ns,
};

pub struct CellSpec {
    pub mode: RecoveryMode,
    pub lane: LaneKind,
    pub repeat: u32,
    pub launch_index: usize,
}

pub struct CellOutcome {
    pub value: Value,
    pub eligible: bool,
    pub p99_ns: Option<u64>,
    pub input_digest: String,
}

pub fn run(
    workspace: &mut Workspace,
    options: &Options,
    fixture: &Fixture,
    input_digest: &str,
    spec: &CellSpec,
) -> CellOutcome {
    match run_cell(workspace, options, fixture, input_digest, spec) {
        Ok(outcome) => outcome,
        Err(error) => failed(options, input_digest, spec, error),
    }
}

fn run_cell(
    workspace: &mut Workspace,
    options: &Options,
    fixture: &Fixture,
    input_digest: &str,
    spec: &CellSpec,
) -> Result<CellOutcome> {
    let cell = cell_name(spec.mode, spec.lane);
    let root = workspace.root_path(spec.repeat, &cell);
    workspace::ensure_fresh_root(&root)?;
    let store_options = StoreOptions {
        cache_bytes: options.cache_bytes,
    };
    let mut store = Store::create_with_recovery(&root, store_options, spec.mode)
        .map_err(|error| format!("create fresh store {}: {error}", root.display()))?;
    workspace.register_root(&root, &cell)?;

    let measured = measure(
        workspace,
        options,
        fixture,
        input_digest,
        spec,
        &cell,
        &mut store,
    );
    drop(store);
    let removal = workspace.remove_root(&root);
    match (measured, removal) {
        (Ok(mut outcome), Ok(())) => {
            if let Some(object) = outcome.value.as_object_mut() {
                object.insert("root_removed".into(), json!(true));
            }
            Ok(outcome)
        }
        (Ok(mut outcome), Err(error)) => {
            if let Some(object) = outcome.value.as_object_mut() {
                object.insert("root_removed".into(), json!(false));
                object.insert("root_preservation".into(), json!(error));
            }
            Ok(outcome)
        }
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(removal)) => Err(format!("{error}; root removal failed: {removal}")),
    }
}

fn measure(
    workspace: &mut Workspace,
    options: &Options,
    fixture: &Fixture,
    input_digest: &str,
    spec: &CellSpec,
    cell: &str,
    store: &mut Store,
) -> Result<CellOutcome> {
    let seed_started = Instant::now();
    let seed_deadline = Duration::from_millis(options.max_wall_ms);
    let info = store
        .info()
        .map_err(|error| format!("fresh store info: {error}"))?;
    let store_id = info.store_id;
    for sequence in 1..=fixture.initial_transactions {
        if seed_started.elapsed() >= seed_deadline {
            return Err(format!(
                "seeding exceeded the {} ms cell wall bound at transaction {sequence}",
                options.max_wall_ms
            ));
        }
        let receipt = store
            .commit(&fixture.initial_request(sequence))
            .map_err(|error| format!("seed commit {sequence}: {error}"))?;
        if receipt.store_id != store_id || receipt.sequence != sequence || receipt.events != 1 {
            return Err(format!(
                "seed receipt {sequence}: sequence {} events {} store mismatch",
                receipt.sequence, receipt.events
            ));
        }
    }
    let seed_wall_ns = elapsed_ns(seed_started);
    let seeded = store
        .info()
        .map_err(|error| format!("seeded info: {error}"))?;
    if seeded.head != fixture.initial_transactions {
        return Err(format!(
            "seeded head {} != {} initial transactions",
            seeded.head, fixture.initial_transactions
        ));
    }

    let budget = AuditBudget {
        limits: PageLimits {
            rows: options.audit_rows,
            ..PageLimits::default()
        },
        interval: Duration::from_micros(options.audit_interval_us),
    };
    let mut lane = if spec.lane == LaneKind::Off {
        Lane::start_off(store_id)
    } else {
        let reader = store
            .audit_reader()
            .map_err(|error| format!("audit reader: {error}"))?;
        if reader.store_id() != store_id {
            return Err("audit reader attached to another store".into());
        }
        Lane::start(spec.lane, reader, budget)?
    };
    let initial_cut = store
        .pin(None)
        .map_err(|error| format!("initial pin: {error}"))?;
    let evidence = if options.evidence {
        let name = format!("evidence-repeat{}-{cell}.ndjson", spec.repeat);
        let (path, file) = workspace.create_evidence(&name)?;
        Some(Evidence::new(path, file, options.max_evidence_bytes))
    } else {
        None
    };
    let mut client = Client::new(
        options.clone(),
        fixture.clone(),
        cell.to_string(),
        spec.repeat,
        store_id,
        evidence,
    );
    let window_started = Instant::now();
    let start_unix_ns = unix_ns();
    client.drive(store, &mut lane, window_started, initial_cut)?;
    let at_end = lane.progress();
    let frozen_at = Instant::now();
    let end_unix_ns = unix_ns();
    client.freeze_audit(frozen_at, &at_end);
    let window_wall_ns = super::duration_ns(frozen_at.saturating_duration_since(window_started));
    client.wall_hit |= window_wall_ns > options.max_wall_ms.saturating_mul(1_000_000);
    let unix_span_ns = start_unix_ns
        .zip(end_unix_ns)
        .map(|(start, end)| end.saturating_sub(start));
    let unix_minus_monotonic_ns = unix_minus_monotonic(start_unix_ns, end_unix_ns, window_wall_ns);
    let evidence_report = client.finish_evidence();
    let post_stop = lane.stop();
    let info_after = store
        .info()
        .map_err(|error| format!("post-window info: {error}"))?;

    let committed = client.committed();
    let expected_head = fixture.initial_transactions.saturating_add(committed);
    let final_head = info_after.head;
    let oracle = oracle::verify(store, fixture, input_digest, committed, client.acks())?;
    let info_final = store
        .info()
        .map_err(|error| format!("post-oracle info: {error}"))?;

    let p99_ns = client.completion_p99();
    let completed_ops = client.completed_ops();
    let attempted_ops = client.attempted_ops();
    let client_errors = client.error_count();
    let offered_ops = options.offered_ops();
    let (post_stop_value, post_stop_ok, audit_failure) = post_stop_report(post_stop, &at_end);
    let audit_target = at_end.target;
    let target_head = audit_target.map_or(0, |cut| cut.sequence);
    let audit_target_present = audit_target.is_some();
    let audit_error = if audit_target_present {
        at_end.failure.clone().or_else(|| audit_failure.clone())
    } else {
        Some("no window-end audit target".to_owned())
    };
    let error_count = client_errors.saturating_add(u64::from(audit_error.is_some()));
    let audit_target_is_final = audit_target_present && target_head == final_head;
    let audit_consistent =
        at_end.audited_through <= target_head && at_end.audited_through <= final_head;
    let head_matches = final_head == expected_head
        && info_final.head == final_head
        && info_final.events == info_after.events;
    let evidence_ok = match &evidence_report {
        None => true,
        Some(report) => {
            !report.capped
                && report.dropped == 0
                && report.error.is_none()
                && report.lines == attempted_ops
        }
    };
    let stats_uncapped = client.samples_dropped() == 0;
    let debt_age = client.debt_json();
    let debt_window_ns = debt_age["window_end_ns"].as_u64().unwrap_or(0);
    let debt_gap_ns = debt_age["max_sample_gap_ns"].as_u64().unwrap_or(0);
    let timing_ok = client.write_timing_complete();
    let raw_ok =
        client.raw_rows() == attempted_ops && client.stamps_monotonic() && client.timing_coherent();
    let debt_ok = client.debt_valid()
        && client.debt_samples() >= completed_ops.saturating_add(2)
        && debt_window_ns > 0
        && debt_gap_ns > 0
        && debt_gap_ns <= debt_window_ns;
    let bounded = !client.wall_hit
        && client.stop().is_none()
        && completed_ops == offered_ops
        && attempted_ops == offered_ops
        && committed == options.cycles
        && audit_target_present
        && seed_wall_ns <= options.max_wall_ms.saturating_mul(1_000_000)
        && evidence_ok
        && stats_uncapped
        && timing_ok
        && raw_ok
        && debt_ok;
    let oracle_bounded = oracle.value["verify_ns"]
        .as_u64()
        .is_some_and(|ns| ns <= options.max_wall_ms.saturating_mul(1_000_000));
    let eligible = bounded
        && oracle_bounded
        && oracle.ok
        && error_count == 0
        && audit_consistent
        && audit_target_is_final
        && post_stop_ok
        && head_matches
        && p99_ns.is_some();

    let audit = json!({
        "audited_through": at_end.audited_through,
        "target_head": target_head,
        "target_present": audit_target_present,
        "pages": at_end.pages,
        "decoded_bytes": at_end.decoded_bytes,
        "peak_lag": at_end.peak_lag,
        "error": audit_error,
        "service_ns": at_end.service_ns,
        "events": at_end.events,
        "in_flight": at_end.in_flight,
        "target": audit_target.map(|cut| cut.sequence),
        "lag": target_head.saturating_sub(at_end.audited_through),
        "lag_to_final_head": final_head.saturating_sub(at_end.audited_through),
        "debt_age": debt_age,
        "debt_age_valid": debt_ok,
    });
    let telemetry = client.telemetry_json();
    let audit_lease = if spec.lane == LaneKind::Off {
        "none"
    } else {
        "reader"
    };
    let audit_worker = spec.lane == LaneKind::Separate;
    let off_control = spec.lane == LaneKind::Off;
    let value = json!({
        "repeat": spec.repeat,
        "recovery_mode": mode_name(spec.mode),
        "lane": lane_name(spec.lane),
        "audit_lease": audit_lease,
        "audit_worker": audit_worker,
        "off_control": off_control,
        "guard": super::ORACLE_GUARD,
        "input_digest": input_digest,
        "offered_ops": offered_ops,
        "completed_ops": completed_ops,
        "committed": committed,
        "error_count": error_count,
        "p99_ns": p99_ns,
        "final_head": final_head,
        "oracle_ok": oracle.ok,
        "bounded": bounded,
        "audit": audit,
        "cell": cell,
        "launch_index": spec.launch_index,
        "eligible": eligible,
        "stop_reason": client.stop(),
        "wall_deadline_hit": client.wall_hit,
        "audit_consistent": audit_consistent,
        "audit_target_present": audit_target_present,
        "audit_target_is_final": audit_target_is_final,
        "expected_head_from_committed": expected_head,
        "head_matches_expected_and_oracle": head_matches,
        "evidence_integrity_ok": evidence_ok,
        "stats_uncapped": stats_uncapped,
        "oracle_within_wall": oracle_bounded,
        "write_timing_complete": timing_ok,
        "raw_telemetry_ok": raw_ok,
        "debt_age_ok": debt_ok,
        "seed": {
            "transactions": fixture.initial_transactions,
            "logical_bytes": fixture.initial_bytes(),
            "wall_ns": seed_wall_ns,
            "note": "seeding is outside the foreground window and p99",
        },
        "window": {
            "wall_ns": window_wall_ns,
            "planned_ops": offered_ops,
            "attempted_ops": attempted_ops,
            "unserved_ops": offered_ops.saturating_sub(attempted_ops),
            "paced_interval_us": options.paced_interval_us,
            "cycles": options.cycles,
            "ops_per_cycle": OPS_PER_CYCLE,
            "audit_interval_us": options.audit_interval_us,
            "audit_rows": options.audit_rows,
            "deadline_hit": client.wall_hit,
            "start_unix_ns": start_unix_ns,
            "end_unix_ns": end_unix_ns,
            "unix_span_ns": unix_span_ns,
            "unix_minus_monotonic_ns": unix_minus_monotonic_ns,
            "unix_clock_note": "coarse SystemTime co-sample for aligning a separate traced control only; latency, samples, debt ages and the final horizon use the monotonic Instant clock",
            "horizon": "the audit snapshot is the first action after the last handled foreground operation; evidence flush, lane stop and the oracle follow and are never credited",
            "completion_clock": "product_call_end minus the operation's offered wall-clock instant",
        },
        "client": {
            "counters": client.counters_json(),
            "completion": client.p99_json(),
            "samples_dropped": client.samples_dropped(),
            "verification": client.verification_json(),
            "committed_payload_bytes": client.committed_bytes(),
            "telemetry": telemetry,
        },
        "audit_at_window_end": {
            "audited_through": at_end.audited_through,
            "target_head": target_head,
            "target_present": audit_target_present,
            "pages": at_end.pages,
            "events": at_end.events,
            "decoded_bytes": at_end.decoded_bytes,
            "service_ns": at_end.service_ns,
            "peak_lag": at_end.peak_lag,
            "in_flight": at_end.in_flight,
            "failure": at_end.failure,
        },
        "audit_post_stop": post_stop_value,
        "store": {
            "store_id": store_id.to_string(),
            "recovery_mode": info_after.recovery_mode,
            "head_after_window": info_after.head,
            "head_after_oracle": info_final.head,
            "events": info_final.events,
            "logical_payload_bytes": info_final.logical_payload_bytes,
        },
        "oracle": oracle.value,
        "evidence": match evidence_report {
            Some(report) => json!({
                "enabled": true,
                "path": report.path,
                "lines": report.lines,
                "expected_lines": attempted_ops,
                "bytes": report.bytes,
                "capped": report.capped,
                "dropped": report.dropped,
                "error": report.error,
                "integrity_ok": evidence_ok,
            }),
            None => json!({
                "enabled": false,
                "reason": "--no-evidence",
                "integrity_ok": true,
                "note": "no evidence rows were requested; in-memory statistics are used only while uncapped",
            }),
        },
    });
    Ok(CellOutcome {
        value,
        eligible,
        p99_ns,
        input_digest: input_digest.to_string(),
    })
}

fn post_stop_report(
    result: Result<Progress>,
    measured: &Progress,
) -> (Value, bool, Option<String>) {
    match result {
        Ok(progress) => {
            let failure = progress.failure.clone();
            let value = json!({
                "audited_through": progress.audited_through,
                "pages": progress.pages,
                "events": progress.events,
                "decoded_bytes": progress.decoded_bytes,
                "service_ns": progress.service_ns,
                "peak_lag": progress.peak_lag,
                "in_flight": progress.in_flight,
                "failure": failure,
                "credited": false,
                "note": "post-stop evidence only; never credited to the measured window",
                "advanced_past_measurement": progress.audited_through.saturating_sub(measured.audited_through),
            });
            (value, failure.is_none(), failure)
        }
        Err(error) => (
            json!({
                "error": error,
                "credited": false,
                "note": "post-stop evidence only; never credited to the measured window",
            }),
            false,
            Some(error),
        ),
    }
}

fn failed(options: &Options, input_digest: &str, spec: &CellSpec, error: String) -> CellOutcome {
    let value = json!({
        "repeat": spec.repeat,
        "recovery_mode": mode_name(spec.mode),
        "lane": lane_name(spec.lane),
        "audit_lease": if spec.lane == LaneKind::Off { "none" } else { "reader" },
        "audit_worker": spec.lane == LaneKind::Separate,
        "off_control": spec.lane == LaneKind::Off,
        "guard": super::ORACLE_GUARD,
        "input_digest": input_digest,
        "offered_ops": options.offered_ops(),
        "completed_ops": 0,
        "committed": 0,
        "error_count": 1,
        "p99_ns": Value::Null,
        "final_head": 0,
        "oracle_ok": false,
        "bounded": false,
        "audit": {
            "audited_through": 0,
            "target_head": 0,
            "target_present": false,
            "pages": 0,
            "decoded_bytes": 0,
            "peak_lag": 0,
            "error": Value::Null,
            "service_ns": 0,
            "events": 0,
            "in_flight": false,
            "target": Value::Null,
            "lag": 0,
            "lag_to_final_head": 0,
            "debt_age": {
                "oldest_unverified_age_ns": Value::Null,
                "oldest_unverified_sequence": Value::Null,
                "peak_sampled_oldest_ns": 0,
                "samples": 0,
                "max_sample_gap_ns": 0,
                "window_end_ns": 0,
            },
            "debt_age_valid": false,
        },
        "cell": cell_name(spec.mode, spec.lane),
        "launch_index": spec.launch_index,
        "eligible": false,
        "guard": super::ORACLE_GUARD,
        "error": error,
    });
    CellOutcome {
        value,
        eligible: false,
        p99_ns: None,
        input_digest: input_digest.to_string(),
    }
}
