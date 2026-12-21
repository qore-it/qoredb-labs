use std::collections::BTreeMap;

use qoredb_goals::{
    Bound, BoundDirection, GoalError, Metric, RunMode,
    canonical::sha256_hex,
    release::{Candidate, Drill, Limits, Plan, SUITES},
};
use serde_json::{Value, json};

pub const TARGET: u64 = 3_000_000_000_000;
pub const RESERVE: u8 = 20;
pub const PROVISIONED: u64 = 20_000_000_000_000;
pub const USABLE_DISK: u64 = 16_000_000_000_000;
pub const PHYSICAL: u64 = 5_000_000_000_000;
pub const MIN_PEAK: u64 = 15_000_000_000_000;
pub const HEAD: u64 = 1_000_000;
pub const EVENTS: u64 = 4_000_000;
pub const AUDIT_PAGES: u64 = 500_000;
pub const FEED_PAGES: u64 = 500_000;
pub const STORED_FRAME_BYTES: u64 = 4_500_000_000_000;
pub const DECODED_BYTES: u64 = 3_100_000_000_000;
pub const RUN_ID: &str = "release-run-001";
pub const CASES_PER_SUITE: u64 = 2;
pub const MIN_SOAK_SECONDS: u64 = 86_400;
pub const MIN_DURABLE_PAYLOAD_BPS: u64 = 10_000_000;
pub const MAX_COMMIT_P99_US: u64 = 5_000;
pub const MAX_POINT_P99_US: u64 = 10_000;
pub const MAX_COLD_OPEN_MS: u64 = 5_000;
pub const MAX_RECOVERY_MS: u64 = 60_000;
pub const MAX_AUDIT_MS: u64 = 360_000;
pub const MAX_BACKUP_MS: u64 = 600_000;
pub const MAX_RESTORE_MS: u64 = 900_000;
pub const MAX_PEAK_RSS_BYTES: u64 = 8_000_000_000;

const STORE_ID: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

pub const REQUIRED_MODES: [RunMode; 7] = [
    RunMode::ColdOpen,
    RunMode::MixedSustained,
    RunMode::Background,
    RunMode::Recovery,
    RunMode::LostAckRetry,
    RunMode::CorruptInput,
    RunMode::BackupRestore,
];

pub const REQUIRED_SAFETY: [&str; 17] = [
    "source_read_only",
    "atomic_visibility",
    "durability",
    "unclean_recovery",
    "power_loss",
    "lost_ack_retry",
    "corrupt_input",
    "history_continuity",
    "no_false_absence",
    "retention_fences",
    "restore",
    "background_maintenance",
    "upgrade",
    "rollback",
    "access_control",
    "monitoring",
    "reproducible_build",
];

pub const REQUIRED_COST: [&str; 7] = [
    "primary",
    "indexes",
    "backup",
    "restore",
    "temporary",
    "maintenance",
    "compute",
];

pub const EXPECTED_SUITES: [&str; 6] = [
    "build",
    "history",
    "load",
    "recovery",
    "compatibility",
    "operations",
];

#[derive(Clone, Copy)]
pub struct MetricSpec {
    pub name: &'static str,
    pub unit: &'static str,
    pub direction: BoundDirection,
}

pub const METRIC_SPECS: [MetricSpec; 11] = [
    MetricSpec {
        name: "soak_seconds",
        unit: "s",
        direction: BoundDirection::AtLeast,
    },
    MetricSpec {
        name: "durable_payload_bps",
        unit: "B/s",
        direction: BoundDirection::AtLeast,
    },
    MetricSpec {
        name: "commit_p99_us",
        unit: "us",
        direction: BoundDirection::AtMost,
    },
    MetricSpec {
        name: "point_p99_us",
        unit: "us",
        direction: BoundDirection::AtMost,
    },
    MetricSpec {
        name: "cold_open_ms",
        unit: "ms",
        direction: BoundDirection::AtMost,
    },
    MetricSpec {
        name: "recovery_ms",
        unit: "ms",
        direction: BoundDirection::AtMost,
    },
    MetricSpec {
        name: "audit_ms",
        unit: "ms",
        direction: BoundDirection::AtMost,
    },
    MetricSpec {
        name: "backup_ms",
        unit: "ms",
        direction: BoundDirection::AtMost,
    },
    MetricSpec {
        name: "restore_ms",
        unit: "ms",
        direction: BoundDirection::AtMost,
    },
    MetricSpec {
        name: "peak_rss_bytes",
        unit: "B",
        direction: BoundDirection::AtMost,
    },
    MetricSpec {
        name: "peak_disk_bytes",
        unit: "B",
        direction: BoundDirection::AtMost,
    },
];

pub fn setup_sha256() -> String {
    sha256_hex(b"qoredb-single-node-setup-v1")
}

pub fn dataset_sha256() -> String {
    sha256_hex(b"qoredb-single-node-dataset-v1")
}

pub fn manifest_sha256() -> String {
    sha256_hex(b"qoredb-single-node-manifest-v1")
}

pub fn binary_sha256() -> String {
    sha256_hex(b"qoredb-single-node-binary-v1")
}

pub fn feed_sha256() -> String {
    sha256_hex(b"qoredb-single-node-feed-v1")
}

pub fn package_sha256() -> String {
    sha256_hex(b"qoredb-single-node-backup-package-v1")
}

pub fn usable_disk(provisioned: u64, reserve_percent: u8) -> u64 {
    let usable = u128::from(provisioned) * u128::from(100 - reserve_percent) / 100;
    u64::try_from(usable).expect("usable disk fits u64")
}

pub fn limit_u64(plan: &Plan, name: &str) -> u64 {
    let limits = plan.limits.as_ref().expect("plan has limits");
    match name {
        "soak_seconds" => limits.min_soak_seconds,
        "durable_payload_bps" => limits.min_durable_payload_bps,
        "commit_p99_us" => limits.max_commit_p99_us,
        "point_p99_us" => limits.max_point_p99_us,
        "cold_open_ms" => limits.max_cold_open_ms,
        "recovery_ms" => limits.max_recovery_ms,
        "audit_ms" => limits.max_audit_ms,
        "backup_ms" => limits.max_backup_ms,
        "restore_ms" => limits.max_restore_ms,
        "peak_rss_bytes" => limits.max_peak_rss_bytes,
        "peak_disk_bytes" => usable_disk(limits.provisioned_bytes, plan.reserve_percent),
        other => panic!("unknown release metric {other}"),
    }
}

pub fn audit_bytes(logical: u64) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema": "qoredb/release-audit/v1",
        "version": env!("CARGO_PKG_VERSION"),
        "binary_sha256":binary_sha256(),
        "scope": "main",
        "store_id": STORE_ID,
        "head": HEAD,
        "events": EVENTS,
        "logical_payload_bytes": logical,
        "stored_frame_bytes": STORED_FRAME_BYTES,
        "audit_pages": AUDIT_PAGES,
        "feed_pages": FEED_PAGES,
        "decoded_bytes": DECODED_BYTES,
        "feed_sha256": feed_sha256()
    }))
    .expect("audit json")
}

pub fn backup_bytes_with(
    logical: u64,
    physical: u64,
    recovery_mode: &str,
    package: &str,
) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "store": {
            "store_id": STORE_ID,
            "head": HEAD,
            "events": EVENTS,
            "logical_payload_bytes": logical,
            "stored_frame_bytes": STORED_FRAME_BYTES,
            "recovery_mode": recovery_mode
        },
        "physical_bytes": physical,
        "sha256": package
    }))
    .expect("backup json")
}

pub fn backup_bytes(logical: u64) -> Vec<u8> {
    backup_bytes_with(logical, PHYSICAL, "allocator_snapshot", &package_sha256())
}

pub fn build_drill_files(logical: u64) -> [Vec<u8>; 5] {
    let source = audit_bytes(logical);
    let backup = backup_bytes(logical);
    [
        source.clone(),
        backup.clone(),
        backup.clone(),
        backup,
        source,
    ]
}

pub fn drill_check(files: &[Vec<u8>; 5]) -> Result<Drill, GoalError> {
    Drill::check([
        files[0].as_slice(),
        files[1].as_slice(),
        files[2].as_slice(),
        files[3].as_slice(),
        files[4].as_slice(),
    ])
}

pub fn build_suites(candidate: &Candidate, limits: &Limits) -> BTreeMap<String, Vec<u8>> {
    let mut suites = BTreeMap::new();
    for (name, _) in SUITES {
        let cases: Vec<Value> = (1..=CASES_PER_SUITE)
            .map(|index| {
                json!({
                    "id": format!("{name}-case-{index}"),
                    "passed": true,
                    "observation": format!("{name} synthetic boundary observation {index}")
                })
            })
            .collect();
        let raw = serde_json::to_vec(&json!({
            "schema": "qoredb-goals/release-results/v1",
            "name": name,
            "run_id": RUN_ID,
            "subject_sha256": candidate.manifest_sha256,
            "plan_sha256": candidate.plan_sha256,
            "setup_sha256": limits.setup_sha256,
            "dataset_sha256": limits.dataset_sha256,
            "cases": cases
        }))
        .expect("suite results json");
        suites.insert((*name).to_string(), raw);
    }
    suites
}

pub fn metric_and_bound_maps(plan: &Plan) -> (BTreeMap<String, Metric>, BTreeMap<String, Bound>) {
    let mut metrics = BTreeMap::new();
    let mut bounds = BTreeMap::new();
    for spec in METRIC_SPECS {
        let value = limit_u64(plan, spec.name) as f64;
        metrics.insert(
            spec.name.to_string(),
            Metric {
                value,
                unit: spec.unit.to_string(),
            },
        );
        bounds.insert(
            spec.name.to_string(),
            Bound {
                direction: spec.direction,
                limit: value,
            },
        );
    }
    (metrics, bounds)
}
