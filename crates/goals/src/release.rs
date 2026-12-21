//! Review of a bounded ordinary-store release, separate from multi-PB qualification.
use crate::{
    Assessment, BoundDirection, CheckRule, ColdState, Evidence, GateCheck, GateSpec, GoalError,
    RunMode, SourceKind, TaskKey,
    canonical::{is_sha256, sha256_hex},
    evaluate,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod drill;
mod review;
pub use drill::Drill;
pub use review::{Candidate, Review};
#[cfg(test)]
mod tests;

pub const DEFAULT: &[u8] = include_bytes!("../../../examples/release-single-node.json");
pub const DOMAIN: &str = "qoredb.single-node";
pub const PROFILE: &str = "qoredb.single-node.v1";
const TB: u64 = 1_000_000_000_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub candidate: u32,
    pub target_logical_bytes: u64,
    pub reserve_percent: u8,
    pub limits: Option<Limits>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub setup_sha256: String,
    pub dataset_sha256: String,
    pub suite_cases: BTreeMap<String, Vec<String>>,
    pub min_soak_seconds: u64,
    pub min_durable_payload_bps: u64,
    pub max_commit_p99_us: u64,
    pub max_point_p99_us: u64,
    pub max_cold_open_ms: u64,
    pub max_recovery_ms: u64,
    pub max_audit_ms: u64,
    pub max_backup_ms: u64,
    pub max_restore_ms: u64,
    pub max_peak_rss_bytes: u64,
    pub provisioned_bytes: u64,
}

pub const SUITES: &[(&str, &str)] = &[
    (
        "build",
        "Source, locked build, tests and exact binary provenance",
    ),
    (
        "history",
        "One retained main history: complete inventory, transactions, temporal reads, search and replay",
    ),
    (
        "load",
        "Sustained mixed workload with maintenance, RSS, disk and latency tails",
    ),
    (
        "recovery",
        "Unclean restart, durable ACKs, exact retries, corruption and full restore",
    ),
    (
        "compatibility",
        "Upgrade, rollback and format compatibility on a copy",
    ),
    (
        "operations",
        "Access, retention, monitoring, alerts and incident response",
    ),
];
const SAFETY: &[&str] = &[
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

type Result<T> = std::result::Result<T, GoalError>;

fn require(ok: bool, reason: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(GoalError::Invalid(reason.into()))
    }
}

impl Plan {
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let plan: Self = serde_json::from_slice(raw)?;
        plan.validate()?;
        Ok(plan)
    }

    pub fn validate(&self) -> Result<()> {
        require(
            self.schema == "qoredb-goals/single-node-plan/v1" && self.candidate > 0,
            "expected single-node release plan v1 and positive candidate number",
        )?;
        require(
            (TB..=10 * TB).contains(&self.target_logical_bytes),
            "single-node target must be 1–10 decimal TB",
        )?;
        require(
            (20..=80).contains(&self.reserve_percent),
            "release reserve must be 20–80 percent",
        )?;
        if let Some(limits) = &self.limits {
            require(
                is_sha256(&limits.dataset_sha256)
                    && is_sha256(&limits.setup_sha256)
                    && limits.setup_sha256 != limits.dataset_sha256,
                "need distinct installation and dataset pins",
            )?;
            require(
                limits.min_soak_seconds >= 86_400,
                "the release workload needs at least 24 hours",
            )?;
            require(
                limits.suite_cases.len() == SUITES.len()
                    && SUITES.iter().all(|(name, _)| {
                        limits.suite_cases.get(*name).is_some_and(|ids| {
                            let mut seen = BTreeSet::new();
                            !ids.is_empty()
                                && ids.iter().all(|id| {
                                    crate::model::validate_token("case id", id).is_ok()
                                        && seen.insert(id)
                                })
                        })
                    }),
                "freeze distinct case IDs for every release suite",
            )?;
            require(
                limits.provisioned_bytes > 0
                    && limits.provisioned_bytes <= (1 << 53)
                    && self
                        .metrics(limits)
                        .iter()
                        .all(|(_, _, limit, _)| (1..=1 << 53).contains(limit)),
                "release limits must be positive exact integer quantities",
            )?;
        }
        Ok(())
    }

    pub fn name(&self) -> String {
        format!("{}-rc.{}", env!("CARGO_PKG_VERSION"), self.candidate)
    }

    fn metrics(&self, l: &Limits) -> [(&'static str, &'static str, u64, BoundDirection); 11] {
        use BoundDirection::{AtLeast, AtMost};
        let usable = u128::from(l.provisioned_bytes) * u128::from(100 - self.reserve_percent) / 100;
        [
            ("soak_seconds", "s", l.min_soak_seconds, AtLeast),
            (
                "durable_payload_bps",
                "B/s",
                l.min_durable_payload_bps,
                AtLeast,
            ),
            ("commit_p99_us", "us", l.max_commit_p99_us, AtMost),
            ("point_p99_us", "us", l.max_point_p99_us, AtMost),
            ("cold_open_ms", "ms", l.max_cold_open_ms, AtMost),
            ("recovery_ms", "ms", l.max_recovery_ms, AtMost),
            ("audit_ms", "ms", l.max_audit_ms, AtMost),
            ("backup_ms", "ms", l.max_backup_ms, AtMost),
            ("restore_ms", "ms", l.max_restore_ms, AtMost),
            ("peak_rss_bytes", "B", l.max_peak_rss_bytes, AtMost),
            ("peak_disk_bytes", "B", usable as u64, AtMost),
        ]
    }

    pub fn gate(&self) -> Result<GateSpec> {
        use CheckRule::*;
        self.validate()?;
        let mut checks = vec![];
        let mut add = |id: &str, title: &str, rule| {
            checks.push(GateCheck {
                id: id.into(),
                title: title.into(),
                mandatory: true,
                rule,
            })
        };
        add("structure", "Valid observation", EvidenceStructure);
        add(
            "capacity",
            "Retained main-history application bytes",
            MinimumLogicalRetainedBytes {
                bytes: self.target_logical_bytes,
            },
        );
        add(
            "source",
            "Representative source, not a synthetic screen",
            SourceKindIn {
                allowed: vec![SourceKind::RepresentativeCopy, SourceKind::ApprovedTrace],
            },
        );
        add("read_only", "Source is read-only", DatasetReadOnly);
        add("review", "Workload review", RepresentativeReviewed);
        add(
            "semantics",
            "Workload and retention semantics",
            DatasetSemanticsComplete,
        );
        add("runner", "Audited runner", AuditedRunner);
        add("labels", "Run-bound oracle labels", LabelProvenance);
        add("sync", "Sync-honoring local storage", FsSyncRequired);
        add(
            "cold",
            "Cold or mixed state",
            ColdStateIn {
                allowed: vec![ColdState::ColdOpen, ColdState::Mixed],
            },
        );
        add(
            "modes",
            "Complete release exercise",
            ModesInclude {
                modes: vec![
                    RunMode::ColdOpen,
                    RunMode::MixedSustained,
                    RunMode::Background,
                    RunMode::Recovery,
                    RunMode::LostAckRetry,
                    RunMode::CorruptInput,
                    RunMode::BackupRestore,
                ],
            },
        );
        add("boundary", "Declared failure boundary", BoundaryDeclared);
        add(
            "integrity",
            "Explicit integrity guarantees",
            IntegrityProfileDeclared,
        );
        add(
            "restore",
            "Verified backup and restore",
            BackupRestoreVerified,
        );
        add("coverage", "Coverage and freshness", CoverageDeclared);
        add(
            "outcomes",
            "All attempted work reconciled",
            OutcomeAccountingComplete,
        );
        add(
            "cost",
            "Charge live, retained and temporary resources",
            AccountingIncludes {
                categories: [
                    "primary",
                    "indexes",
                    "backup",
                    "restore",
                    "temporary",
                    "maintenance",
                    "compute",
                ]
                .map(String::from)
                .to_vec(),
            },
        );
        add(
            "safety",
            "Recovery, release and operational safety",
            SafetyChecksInclude {
                names: SAFETY.iter().map(|&s| s.into()).collect(),
            },
        );
        for &(name, title) in SUITES {
            add(name, title, VerifiedSuite { name: name.into() });
        }
        if let Some(l) = &self.limits {
            for (name, unit, _, direction) in self.metrics(l) {
                add(
                    &format!("{name}.unit"),
                    name,
                    MetricUnit {
                        name: name.into(),
                        unit: unit.into(),
                    },
                );
                add(
                    &format!("{name}.bound"),
                    name,
                    BoundSatisfied {
                        names: vec![name.into()],
                        direction: Some(direction),
                    },
                );
            }
        }
        let gate = GateSpec {
            domain: DOMAIN.into(),
            version: "v1".into(),
            checks,
        };
        gate.validate()?;
        Ok(gate)
    }

    pub fn describe(&self) -> Result<Value> {
        let gate = self.gate()?;
        let sizing=[1,2,4].map(|factor|{
            let per_copy=self.target_logical_bytes*factor;
            let peak=3*per_copy;
            json!({"physical_to_logical":factor,"each_copy_bytes":per_copy,
                "three_copies_bytes":peak,
                "provisioned_before_scratch_bytes":(peak*100).div_ceil(100-u64::from(self.reserve_percent))})
        });
        let metrics = self.limits.as_ref().map(|l| {
            self.metrics(l).map(|(name,unit,limit,direction)|
            json!({"name":name,"unit":unit,"limit":limit,"direction":direction}))
        });
        Ok(
            json!({"schema":"qoredb-goals/release-plan/v1","profile":PROFILE,"candidate":self.name(),
            "plan":self,"scope":"Linux, one same-user local store, retained main history, offline backup",
            "sizing_scenarios_not_evidence":sizing,"field_gate":gate,"required_bounds":metrics,
            "limits_configured":self.limits.is_some(),"qualification_evidence":false,
            "deployment_authorized":false}),
        )
    }
}
