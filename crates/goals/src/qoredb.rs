//! QoreDB's domain checklist. This module only supplies data: the floor and the
//! declaration checklist. Evaluation remains portable in `gate`.

use crate::compare::PromotionPolicy;
use crate::evidence::{BoundDirection, ColdState, RunMode, SourceKind};
use crate::gate::{CheckRule, GateCheck, GateSpec};

pub const QOREDB_DOMAIN: &str = "qoredb.multi-pb";
pub const QOREDB_GATE_VERSION: &str = "v1";
pub const FLOOR_LOGICAL_RETAINED_BYTES: u64 = 2_000_000_000_000_000;

const SUITES: &[(&str, &str)] = &[
    (
        "whole_domain_history",
        "One domain: reconcile the retained history, old cuts and live outcomes through growth, migration, failure and restore",
    ),
    (
        "G01",
        "Automatic partitioning, clustering, indexing, statistics, compaction and tier adaptation under growth and skew",
    ),
    (
        "G02",
        "Sustained durable ingest bandwidth, useful throughput and latency under mixed traffic and maintenance",
    ),
    (
        "G03",
        "Strict serializability in strong mode: interactive and read-only transactions, predicates, uniqueness, real-time order and atomic recovery",
    ),
    (
        "G04",
        "Writable branch divergence, shared ancestry, pinned snapshots and safe reclamation",
    ),
    (
        "G05",
        "Indexed temporal point selection, source visibility and distinct absence, deletion and coverage states",
    ),
    (
        "G06",
        "Indexed temporal ranges with stable bounded pages, late events and time ties",
    ),
    (
        "G07",
        "Exact ranked text and filters over selected versions, branch visibility, freshness and coverage",
    ),
    (
        "G08",
        "Durable transaction-aware replay to live handoff, stable positions, backpressure and recovery",
    ),
    (
        "G09",
        "Whole-system cost versus controls, storage placement and autonomous ML actions under deterministic safety checks",
    ),
];

const ALL_MODES: [RunMode; 7] = [
    RunMode::ColdOpen,
    RunMode::MixedSustained,
    RunMode::Background,
    RunMode::Recovery,
    RunMode::LostAckRetry,
    RunMode::CorruptInput,
    RunMode::BackupRestore,
];

const SAFETY_CHECKS: &[&str] = &[
    "durability",
    "integrity",
    "source_read_only",
    "unclean_recovery",
    "lost_ack_retry",
    "corrupt_input",
    "restore",
    "background_maintenance",
    "history_continuity",
    "atomic_visibility",
    "no_false_absence",
    "retention_fences",
];

/// The promotion floor and the qualification floor must agree.
pub fn qoredb_policy() -> PromotionPolicy {
    PromotionPolicy {
        holdout_metric: "holdout_score".into(),
        min_holdout_gain: 0.01,
        holdout_direction: crate::model::Direction::Up,
        max_cost_increase_permille: 0,
        minimum_evidence_bytes: FLOOR_LOGICAL_RETAINED_BYTES,
        require_non_screen: true,
        require_audited_runner: true,
        require_accepted_assessment: true,
        required_safety_checks: SAFETY_CHECKS.iter().map(|name| name.to_string()).collect(),
    }
}

/// G01–G09 must hold together on one multi-PB history.
pub fn qoredb_gate() -> GateSpec {
    let mut checks = Vec::new();
    let mut check = |id: &str, title: &str, rule: CheckRule| {
        checks.push(GateCheck {
            id: id.to_string(),
            title: title.to_string(),
            mandatory: true,
            rule,
        });
    };

    check(
        "evidence_structure",
        "Evidence record is structurally valid",
        CheckRule::EvidenceStructure,
    );
    check(
        "logical_floor_multi_pb",
        "At least 2 PB of retained logical application payload in one domain",
        CheckRule::MinimumLogicalRetainedBytes {
            bytes: FLOOR_LOGICAL_RETAINED_BYTES,
        },
    );
    for &(id, title) in SUITES {
        check(id, title, CheckRule::VerifiedSuite { name: id.into() });
    }
    check(
        "source_read_only",
        "Source copy or approved trace is read-only",
        CheckRule::DatasetReadOnly,
    );
    check(
        "source_not_synthetic_screen",
        "Source is an approved trace or representative copy, not a small synthetic screen",
        CheckRule::SourceKindIn {
            allowed: vec![SourceKind::ApprovedTrace, SourceKind::RepresentativeCopy],
        },
    );
    check(
        "representativeness_reviewed",
        "Representativeness is reviewed and noted",
        CheckRule::RepresentativeReviewed,
    );
    check(
        "dataset_semantics",
        "Source format, event sizes, transaction shape, skew, history, late events, deletions, retention and retry IDs are declared",
        CheckRule::DatasetSemanticsComplete,
    );
    check(
        "audited_runner",
        "Evidence was produced through a declared audited runner channel",
        CheckRule::AuditedRunner,
    );
    check(
        "label_provenance",
        "Holdout labels were produced by the runner and bind to this run and case",
        CheckRule::LabelProvenance,
    );
    check(
        "run_modes",
        "Cold open, mixed sustained, background, recovery, lost-ACK retry, corrupt input and backup/restore were exercised",
        CheckRule::ModesInclude {
            modes: ALL_MODES.to_vec(),
        },
    );
    check(
        "cold_or_mixed_state",
        "Campaign is not a warm-only microbenchmark",
        CheckRule::ColdStateIn {
            allowed: vec![ColdState::ColdOpen, ColdState::Mixed],
        },
    );
    check(
        "filesystem_sync",
        "Filesystem honors sync",
        CheckRule::FsSyncRequired,
    );
    check(
        "run_duration",
        "Sustained campaign ran for at least one hour",
        CheckRule::MinimumMetricValue {
            name: "run_duration_seconds".into(),
            minimum: 3600.0,
        },
    );

    for (name, unit) in [
        ("latency_p50_ms", "ms"),
        ("latency_p95_ms", "ms"),
        ("latency_p99_ms", "ms"),
        ("recovery_seconds", "s"),
        ("restore_seconds", "s"),
        ("readiness_seconds", "s"),
        ("audit_seconds", "s"),
        ("useful_throughput_ops_s", "ops/s"),
        ("ingest_accepted_ops_s", "ops/s"),
        ("ingest_accepted_bytes_s", "bytes/s"),
        ("memory_peak_bytes", "bytes"),
        ("maintenance_backlog_seconds", "s"),
        ("oldest_unverified_age_seconds", "s"),
        ("temporary_space_peak_bytes", "bytes"),
        ("io_read_bytes", "bytes"),
        ("io_write_bytes", "bytes"),
        ("run_duration_seconds", "s"),
    ] {
        check(
            &format!("metric_unit_{name}"),
            &format!("{name} is measured in {unit}"),
            CheckRule::MetricUnit {
                name: name.into(),
                unit: unit.into(),
            },
        );
    }

    check(
        "io_metrics",
        "Read and write I/O are observed",
        CheckRule::MetricPresent {
            names: vec!["io_read_bytes".into(), "io_write_bytes".into()],
        },
    );

    let upper_bounds = [
        "latency_p50_ms",
        "latency_p95_ms",
        "latency_p99_ms",
        "recovery_seconds",
        "restore_seconds",
        "readiness_seconds",
        "audit_seconds",
        "memory_peak_bytes",
        "maintenance_backlog_seconds",
        "oldest_unverified_age_seconds",
        "temporary_space_peak_bytes",
        "io_read_bytes",
        "io_write_bytes",
    ];
    let lower_bounds = [
        "useful_throughput_ops_s",
        "ingest_accepted_ops_s",
        "ingest_accepted_bytes_s",
    ];

    check(
        "slo_bounds_upper",
        "Latency, recovery, restore, readiness, audit, memory, backlog, verification age, temporary space and I/O meet declared upper bounds",
        CheckRule::BoundSatisfied {
            names: upper_bounds.iter().map(|name| name.to_string()).collect(),
            direction: Some(BoundDirection::AtMost),
        },
    );
    check(
        "slo_bounds_lower",
        "Useful throughput and accepted ingest rate and bandwidth meet declared lower bounds",
        CheckRule::BoundSatisfied {
            names: lower_bounds.iter().map(|name| name.to_string()).collect(),
            direction: Some(BoundDirection::AtLeast),
        },
    );

    check(
        "charged_costs",
        "Storage, branches, requests, transfer, compute, energy, maintenance and optimisation costs are charged",
        CheckRule::AccountingIncludes {
            categories: [
                "data",
                "indexes",
                "retry_state",
                "copies",
                "compaction",
                "rebuild",
                "temporary_space",
                "maintenance",
                "branch_history",
                "requests",
                "transfer",
                "migration",
                "compute_energy",
                "model_and_telemetry",
            ]
            .iter()
            .map(|category| category.to_string())
            .collect(),
        },
    );
    check(
        "integrity_profile",
        "Durability profile, read verification and artifact digests are declared",
        CheckRule::IntegrityProfileDeclared,
    );
    check(
        "backup_restore_verified",
        "Backup and restore are verified, not merely attempted",
        CheckRule::BackupRestoreVerified,
    );
    check(
        "qualification_boundary",
        "Deployment, durability boundary and separate failure classes are declared",
        CheckRule::BoundaryDeclared,
    );
    check(
        "coverage_declared",
        "Freshness and coverage are declared",
        CheckRule::CoverageDeclared,
    );
    check(
        "outcome_accounting",
        "Attempted, accepted, refused, repeated, unacknowledged and independently accepted work are separated and consistent",
        CheckRule::OutcomeAccountingComplete,
    );
    check(
        "safety_checks",
        "Durability, recovery, history continuity, atomicity, absence and retention safety checks passed",
        CheckRule::SafetyChecksInclude {
            names: SAFETY_CHECKS.iter().map(|name| name.to_string()).collect(),
        },
    );

    GateSpec {
        domain: QOREDB_DOMAIN.into(),
        version: QOREDB_GATE_VERSION.into(),
        checks,
    }
}
