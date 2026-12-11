//! Shared fixtures. These are declarations, not a real 10 TB run: the byte count
//! is asserted in JSON, so they verify framework logic, not physical capacity.

use std::collections::BTreeMap;

use qoredb_goals::{
    Accounting, Bound, BoundDirection, Boundary, ColdState, Coverage, Dataset, DatasetSemantics,
    Environment, Evidence, Holdout, Integrity, Metric, Nomination, OutcomeAccounting, PolicyChange,
    PredictedEffect, RunMode, Runner, SafetyCheck, SourceKind, TaskKey, runner_label,
};
use qoredb_goals::{Direction, ModelIdentity};

pub fn task() -> TaskKey {
    TaskKey::new("qoredb.10tb", "steady-ingest-recovery")
}

pub fn nomination_for(
    id: &str,
    training: &[&str],
    holdout: &[&str],
    memory: &[&str],
) -> Nomination {
    Nomination {
        schema: "qoredb-goals/nomination/v1".into(),
        id: id.into(),
        task: task(),
        model: ModelIdentity {
            name: "memrl-alma-test".into(),
            version: "1".into(),
            provider: None,
        },
        change: PolicyChange {
            prompt: Some("use replay checkpoints after lost ACK".into()),
            skills: vec!["test-time-memory".into()],
            retrieval: Some("audited archive nearest failure family".into()),
            ranking: None,
            weights: BTreeMap::from([("memory_weight".into(), 0.7)]),
        },
        hypothesis: "retrieval from prior audited recovery runs reduces rework".into(),
        predicted_effect: PredictedEffect {
            metric: "holdout_score".into(),
            direction: Direction::Up,
            minimum_relative: 0.01,
        },
        training_case_digests: training.iter().map(|value| value.to_string()).collect(),
        holdout_case_digests: holdout.iter().map(|value| value.to_string()).collect(),
        memory_run_ids: memory.iter().map(|value| value.to_string()).collect(),
    }
}

pub fn evidence(
    run_id: &str,
    nomination_id: Option<&str>,
    snapshot: &str,
    cases: &[&str],
    score: f64,
) -> Evidence {
    let metrics = BTreeMap::from([
        ("holdout_score".into(), metric(score, "ratio")),
        ("latency_p50_ms".into(), metric(5.0, "ms")),
        ("latency_p95_ms".into(), metric(20.0, "ms")),
        ("latency_p99_ms".into(), metric(40.0, "ms")),
        ("recovery_seconds".into(), metric(60.0, "s")),
        ("restore_seconds".into(), metric(120.0, "s")),
        ("readiness_seconds".into(), metric(10.0, "s")),
        ("audit_seconds".into(), metric(300.0, "s")),
        ("useful_throughput_ops_s".into(), metric(1000.0, "ops/s")),
        ("ingest_accepted_ops_s".into(), metric(500.0, "ops/s")),
        ("memory_peak_bytes".into(), metric(1_000_000_000.0, "bytes")),
        ("maintenance_backlog_seconds".into(), metric(30.0, "s")),
        (
            "temporary_space_peak_bytes".into(),
            metric(10_000_000_000.0, "bytes"),
        ),
        ("io_read_bytes".into(), metric(1_000_000_000_000.0, "bytes")),
        (
            "io_write_bytes".into(),
            metric(1_000_000_000_000.0, "bytes"),
        ),
        ("run_duration_seconds".into(), metric(7200.0, "s")),
    ]);
    let bounds = BTreeMap::from([
        (
            "latency_p50_ms".into(),
            bound(BoundDirection::AtMost, 100.0),
        ),
        (
            "latency_p95_ms".into(),
            bound(BoundDirection::AtMost, 200.0),
        ),
        (
            "latency_p99_ms".into(),
            bound(BoundDirection::AtMost, 500.0),
        ),
        (
            "recovery_seconds".into(),
            bound(BoundDirection::AtMost, 600.0),
        ),
        (
            "restore_seconds".into(),
            bound(BoundDirection::AtMost, 1200.0),
        ),
        (
            "readiness_seconds".into(),
            bound(BoundDirection::AtMost, 60.0),
        ),
        (
            "audit_seconds".into(),
            bound(BoundDirection::AtMost, 3600.0),
        ),
        (
            "useful_throughput_ops_s".into(),
            bound(BoundDirection::AtLeast, 100.0),
        ),
        (
            "ingest_accepted_ops_s".into(),
            bound(BoundDirection::AtLeast, 50.0),
        ),
        (
            "memory_peak_bytes".into(),
            bound(BoundDirection::AtMost, 8_000_000_000.0),
        ),
        (
            "maintenance_backlog_seconds".into(),
            bound(BoundDirection::AtMost, 300.0),
        ),
        (
            "temporary_space_peak_bytes".into(),
            bound(BoundDirection::AtMost, 100_000_000_000.0),
        ),
        (
            "io_read_bytes".into(),
            bound(BoundDirection::AtMost, 1_000_000_000_000_000.0),
        ),
        (
            "io_write_bytes".into(),
            bound(BoundDirection::AtMost, 1_000_000_000_000_000.0),
        ),
    ]);
    let labels = cases
        .iter()
        .map(|case| runner_label(run_id, case, "accepted").expect("label digest"))
        .collect();
    Evidence {
        schema: "qoredb-goals/evidence/v1".into(),
        run_id: run_id.into(),
        nomination_id: nomination_id.map(str::to_string),
        task: task(),
        runner: Runner {
            name: "audited-local-runner".into(),
            version: "1".into(),
            audited: true,
        },
        environment: Environment {
            profile: "linux-single-host-sync".into(),
            host: "test-host".into(),
            cold_state: ColdState::Mixed,
            fs_sync: true,
        },
        dataset: Dataset {
            source_kind: SourceKind::RepresentativeCopy,
            logical_retained_bytes: 10_000_000_000_000,
            read_only: true,
            representative_reviewed: true,
            review_note: "approved trace shape; owner review recorded".into(),
            digest: "dataset-10tb-representative-a".into(),
            semantics: DatasetSemantics {
                source_format: true,
                event_sizes: true,
                transaction_shape: true,
                key_skew: true,
                history_depth: true,
                late_events: true,
                deletions: true,
                retention: true,
                retry_ids: true,
            },
        },
        modes: vec![
            RunMode::ColdOpen,
            RunMode::MixedSustained,
            RunMode::Background,
            RunMode::Recovery,
            RunMode::LostAckRetry,
            RunMode::CorruptInput,
            RunMode::BackupRestore,
        ],
        metrics,
        bounds,
        outcomes: OutcomeAccounting {
            attempted: 120,
            accepted: 110,
            refused: 5,
            repeated: 3,
            unacknowledged: 2,
            independently_accepted: 100,
            cost_micro_usd: 1_000_000,
        },
        labels,
        holdout: Holdout {
            snapshot_digest: snapshot.into(),
            case_digests: cases.iter().map(|case| case.to_string()).collect(),
        },
        safety: [
            "durability",
            "integrity",
            "source_read_only",
            "unclean_recovery",
            "lost_ack_retry",
            "corrupt_input",
            "restore",
            "background_maintenance",
        ]
        .iter()
        .map(|name| SafetyCheck {
            name: name.to_string(),
            passed: true,
        })
        .collect(),
        accounting: Accounting {
            charged: [
                "data",
                "indexes",
                "retry_state",
                "copies",
                "compaction",
                "rebuild",
                "temporary_space",
                "maintenance",
            ]
            .iter()
            .map(|category| category.to_string())
            .collect(),
        },
        integrity: Integrity {
            durability_profile: "fsync before acknowledgement".into(),
            read_verification: "full byte reread after copy; restore checksum pass".into(),
            backup_verified: true,
            restore_verified: true,
            artifact_digests: vec!["sha256:runner-artifact".into()],
        },
        boundary: Boundary {
            qualified_profile: "single Linux host, sync-honoring filesystem".into(),
            separate_failure_classes: vec!["power-loss".into(), "replica-loss".into()],
        },
        coverage: Coverage {
            freshness: "cold open plus sustained mixed load; declared before comparison".into(),
            coverage: "all retained namespaces and historical replay ranges".into(),
        },
    }
}

pub fn metric(value: f64, unit: &str) -> Metric {
    Metric {
        value,
        unit: unit.into(),
    }
}

pub fn bound(direction: BoundDirection, limit: f64) -> Bound {
    Bound { direction, limit }
}
