use super::*;
use crate::bench_server::workload::{SEED, Workload};

fn workload() -> Workload {
    Workload {
        seed: SEED,
        clients: 2,
        operations: 2,
        payload_bytes: 8,
    }
}

fn run(mode: &str) -> RunRow {
    let ids = crate::bench_server::runner::CHECK_IDS;
    let latencies = [
        ("commit", 4),
        ("pin", 8),
        ("point", 10),
        ("feed", 4),
        ("info", 2),
    ]
    .into_iter()
    .map(|(op, count)| LatencyRow {
        op: op.into(),
        count,
        p50_us: 100,
        p95_us: 200,
        p99_us: 200,
        max_us: 250,
    })
    .collect();
    RunRow {
        publication: None,
        mode: mode.into(),
        status: "passed".into(),
        clients: 2,
        concurrency: 2,
        operations: 2,
        commits: 4,
        logical_payload_bytes: 32,
        measured_seconds: 0.5,
        committed_txns_per_s: 8.0,
        payload_bytes_per_s: 64.0,
        readiness_seconds: 0.01,
        latencies,
        store: Some(StoreRow {
            store_id: "a".repeat(32),
            head: 4,
            events: 4,
            logical_payload_bytes: 32,
            stored_frame_bytes: 320,
            file_bytes: 65536,
        }),
        recovery: Some(RecoveryRow {
            acked_commits: 4,
            recover_seconds: 0.25,
            restart_seconds: 0.3,
            restored_head: 4,
            acked_prefix_present: true,
        }),
        checks: ids
            .iter()
            .map(|id| CheckRow {
                id: (*id).into(),
                status: "passed".into(),
                passed: 1,
                failed: 0,
                detail: String::new(),
            })
            .collect(),
        counts: Counts {
            checks: ids.len() as u64,
            passed: ids.len() as u64,
            failed: 0,
            unchecked: 0,
        },
        errors: Vec::new(),
    }
}

fn report() -> Report {
    Report::new(
        &fake_binary_artifact(),
        workload().row(),
        vec![run("serial"), run("concurrent")],
        None,
        None,
    )
}

fn fake_binary_artifact() -> super::super::process::Binary {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("qoredb");
    std::fs::write(&path, b"fake").expect("write");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
    super::super::process::Binary::trust(path.to_str().expect("utf8")).expect("binary")
}

#[test]
fn percentiles_use_nearest_rank() {
    let samples: Vec<u64> = (1..=100).collect();
    let row = summarize("commit", &samples);
    assert_eq!(row.count, 100);
    assert_eq!(row.p50_us, 50);
    assert_eq!(row.p95_us, 95);
    assert_eq!(row.p99_us, 99);
    assert_eq!(row.max_us, 100);
    assert_eq!(summarize("pin", &[7]).p99_us, 7);
}

#[test]
fn matching_baselines_are_accepted_and_deltas_are_signed() {
    let text = serde_json::to_vec(&report()).expect("json");
    let source = baseline(&text, &workload(), "prior.json").expect("baseline");
    let mut slower = run("concurrent");
    slower.committed_txns_per_s = 4.0;
    let delta = source.delta(&[run("serial"), slower]);
    assert_eq!(delta.status, "passed");
    let mode = delta
        .modes
        .iter()
        .find(|mode| mode.mode == "concurrent")
        .expect("mode");
    assert_eq!(mode.committed_txns_per_s_permille, Some(-500));
    assert_eq!(mode.recover_seconds_permille, Some(0));
}

#[test]
fn mismatched_workloads_and_corrupt_reports_are_rejected() {
    let text = serde_json::to_vec(&report()).expect("json");
    assert!(
        baseline(
            &text,
            &Workload {
                operations: 3,
                ..workload()
            },
            "prior.json"
        )
        .is_err()
    );
    assert!(baseline(b"{not json", &workload(), "prior.json").is_err());
    assert!(baseline(br#"{"schema":"other"}"#, &workload(), "prior.json").is_err());
    let mut value: serde_json::Value = serde_json::from_slice(&text).expect("json");
    value["schema"] = serde_json::json!("qoredb-goals/check-store-report/v1");
    let other = serde_json::to_vec(&value).expect("json");
    assert!(baseline(&other, &workload(), "prior.json").is_err());
}

#[test]
fn baseline_recomputes_rates_counts_samples_and_recovery() {
    for fault in [
        "mode",
        "rate",
        "latency",
        "samples",
        "counts",
        "inventory",
        "restored",
    ] {
        let mut r = report();
        let arm = &mut r.runs[0];
        match fault {
            "mode" => arm.mode = "concurrent".into(),
            "rate" => arm.committed_txns_per_s += 1.0,
            "latency" => arm.latencies[1].p99_us = 1,
            "samples" => arm.latencies[2].count = 0,
            "counts" => arm.counts.passed += 1,
            "inventory" => arm.checks[0].id = "unrelated".into(),
            _ => arm.recovery.as_mut().unwrap().restored_head = 3,
        }
        assert!(
            baseline(&serde_json::to_vec(&r).unwrap(), &workload(), "prior.json").is_err(),
            "{fault}"
        );
    }
}

#[test]
fn legacy_reports_have_no_group_observations_and_grouped_results_must_balance() {
    let mut prior = serde_json::to_value(report()).unwrap();
    prior["schema"] = serde_json::json!(V1);
    prior.as_object_mut().unwrap().remove("group_size");
    let read = |value: &serde_json::Value| {
        baseline(&serde_json::to_vec(value).unwrap(), &workload(), "baseline")
    };
    assert_eq!(read(&prior).unwrap().group_size, 1);
    prior["group_size"] = serde_json::json!(4);
    assert!(read(&prior).is_err());
    prior["schema"] = serde_json::json!(REPORT_SCHEMA);
    assert!(read(&prior).is_err());
    for row in prior["runs"].as_array_mut().unwrap() {
        row["publication"] = serde_json::json!({"group_size":4,"requests":4,"positions":4,"replays":0,
            "rejected":0,"failed":0,"isolated_batches":0,"durable_commits":2,"shared_commits":2,
            "shared_positions":4,"largest_group":2});
    }
    assert_eq!(read(&prior).unwrap().group_size, 4);
    for (field, n) in [
        ("group_size", 3),
        ("largest_group", 3),
        ("shared_positions", 3),
        ("shared_commits", 0),
        ("positions", 3),
        ("replays", 1),
        ("failed", 1),
        ("durable_commits", u64::MAX),
    ] {
        let mut bad = prior.clone();
        bad["runs"][0]["publication"][field] = serde_json::json!(n);
        assert!(read(&bad).is_err(), "{field}");
    }
}

#[test]
fn comparison_binds_the_same_generated_history() {
    let comparison = compare_modes(&[run("serial"), run("concurrent")]).expect("comparison");
    assert!(comparison.same_generated_history);
    assert_eq!(comparison.txn_rate_permille, Some(0));
    let mut different = run("concurrent");
    different.commits = 3;
    assert!(
        !compare_modes(&[run("serial"), different])
            .expect("comparison")
            .same_generated_history
    );
}

#[test]
fn failed_runs_make_the_report_fail() {
    let mut failed = run("concurrent");
    failed.counts.failed = 1;
    failed.checks[0].status = "failed".into();
    failed.checks[0].detail = "detail".into();
    let report = Report::new(
        &fake_binary_artifact(),
        workload().row(),
        vec![run("serial"), failed],
        None,
        None,
    );
    assert_eq!(report.status, "failed");
    assert!(!report.failures.is_empty());
}
