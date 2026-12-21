use std::collections::{BTreeMap, BTreeSet};

pub use crate::fixture_schema::*;

use qoredb_goals::{
    Accounting, Boundary, ColdState, Coverage, Dataset, DatasetSemantics, Environment, Evidence,
    GoalError, Holdout, Integrity, LabelSource, LabeledCase, OutcomeAccounting, Runner,
    SafetyCheck, SourceKind, SuiteReport, TaskKey, Verification,
    canonical::{label_digest, sha256_hex},
    release::{Candidate, DOMAIN, Drill, PROFILE, Plan, Review, SUITES},
};
use serde_json::json;

pub struct Fixture {
    pub plan_raw: Vec<u8>,
    pub plan: Plan,
    pub candidate: Candidate,
    pub drill: Drill,
    pub drill_files: [Vec<u8>; 5],
    pub evidence: Evidence,
    pub suites: BTreeMap<String, Vec<u8>>,
}

impl Fixture {
    pub fn new() -> Self {
        let setup = setup_sha256();
        let dataset = dataset_sha256();
        let cases = EXPECTED_SUITES
            .map(|name| (name, [format!("{name}-case-1"), format!("{name}-case-2")]))
            .into_iter()
            .collect::<BTreeMap<_, _>>();
        let limits_json = json!({
            "setup_sha256": setup,
            "dataset_sha256": dataset,
            "suite_cases": cases,
            "min_soak_seconds": MIN_SOAK_SECONDS,
            "min_durable_payload_bps": MIN_DURABLE_PAYLOAD_BPS,
            "max_commit_p99_us": MAX_COMMIT_P99_US,
            "max_point_p99_us": MAX_POINT_P99_US,
            "max_cold_open_ms": MAX_COLD_OPEN_MS,
            "max_recovery_ms": MAX_RECOVERY_MS,
            "max_audit_ms": MAX_AUDIT_MS,
            "max_backup_ms": MAX_BACKUP_MS,
            "max_restore_ms": MAX_RESTORE_MS,
            "max_peak_rss_bytes": MAX_PEAK_RSS_BYTES,
            "provisioned_bytes": PROVISIONED
        });
        let plan_raw = serde_json::to_vec(&json!({
            "schema": "qoredb-goals/single-node-plan/v1",
            "candidate": 1,
            "target_logical_bytes": TARGET,
            "reserve_percent": RESERVE,
            "limits": limits_json
        }))
        .expect("plan json");
        let plan = Plan::parse(&plan_raw).expect("valid release plan");
        let candidate = Candidate {
            manifest_sha256: manifest_sha256(),
            binary_sha256: binary_sha256(),
            plan_sha256: sha256_hex(&plan_raw),
            store_passed: true,
            performance_passed: true,
        };
        let drill_files = build_drill_files(TARGET);
        let drill = drill_check(&drill_files).expect("valid drill");
        let limits = plan.limits.as_ref().expect("limits configured");
        let suites = build_suites(&candidate, limits);
        let reports = SUITES
            .iter()
            .map(|(name, _)| SuiteReport {
                name: (*name).to_string(),
                planned: CASES_PER_SUITE,
                checked: CASES_PER_SUITE,
                failed: 0,
                results_sha256: sha256_hex(&suites[*name]),
            })
            .collect();
        let verification = Verification {
            plan_sha256: candidate.plan_sha256.clone(),
            subject_sha256: candidate.manifest_sha256.clone(),
            reports,
        };
        let (metrics, bounds) = metric_and_bound_maps(&plan);
        let holdout_cases = ["release-case-a", "release-case-b"];
        let labels = holdout_cases
            .iter()
            .map(|case| LabeledCase {
                case_digest: (*case).to_string(),
                label: "accepted".to_string(),
                source: LabelSource::Runner,
                observation_digest: label_digest(RUN_ID, case, "accepted").expect("label digest"),
            })
            .collect();
        let evidence = Evidence {
            schema: "qoredb-goals/evidence/v1".to_string(),
            run_id: RUN_ID.to_string(),
            nomination_id: None,
            task: TaskKey::new(DOMAIN, "release"),
            runner: Runner {
                name: "audited-release-runner".to_string(),
                version: "1".to_string(),
                audited: true,
            },
            environment: Environment {
                profile: PROFILE.to_string(),
                host: "single-node-synthetic-test".to_string(),
                cold_state: ColdState::Mixed,
                fs_sync: true,
            },
            dataset: Dataset {
                source_kind: SourceKind::RepresentativeCopy,
                logical_retained_bytes: TARGET,
                read_only: true,
                representative_reviewed: true,
                review_note: "owner-reviewed representative release boundary dataset".to_string(),
                digest: dataset.clone(),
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
            modes: REQUIRED_MODES.to_vec(),
            metrics,
            bounds,
            outcomes: OutcomeAccounting {
                attempted: 120,
                accepted: 100,
                refused: 8,
                repeated: 7,
                unacknowledged: 5,
                independently_accepted: 100,
                cost_micro_usd: 123_456,
            },
            labels,
            holdout: Holdout {
                snapshot_digest: "release-holdout-snapshot-v1".to_string(),
                case_digests: holdout_cases
                    .iter()
                    .map(|case| (*case).to_string())
                    .collect(),
            },
            safety: REQUIRED_SAFETY
                .iter()
                .map(|name| SafetyCheck {
                    name: (*name).to_string(),
                    passed: true,
                })
                .collect(),
            accounting: Accounting {
                charged: REQUIRED_COST
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect(),
            },
            integrity: Integrity {
                durability_profile: "sync before acknowledgement".to_string(),
                read_verification: "full byte reread and restored audit comparison".to_string(),
                backup_verified: true,
                restore_verified: true,
                artifact_digests: Vec::new(),
            },
            boundary: Boundary {
                qualified_profile: PROFILE.to_string(),
                separate_failure_classes: vec![
                    "power-loss".to_string(),
                    "local-disk-loss".to_string(),
                    "operator-error".to_string(),
                ],
            },
            coverage: Coverage {
                freshness: "cold open and mixed sustained exercise".to_string(),
                coverage: "retained main history, offline backup and restored audit".to_string(),
            },
            verification: Some(verification),
        };
        let mut fixture = Self {
            plan_raw,
            plan,
            candidate,
            drill,
            drill_files,
            evidence,
            suites,
        };
        fixture.refresh_receipts_and_artifacts();
        fixture
    }

    pub fn refresh_receipts_and_artifacts(&mut self) {
        {
            let series = self
                .evidence
                .verification
                .as_mut()
                .expect("verification configured");
            series.plan_sha256 = self.candidate.plan_sha256.clone();
            series.subject_sha256 = self.candidate.manifest_sha256.clone();
            for report in &mut series.reports {
                if let Some(raw) = self.suites.get(&report.name) {
                    report.results_sha256 = sha256_hex(raw);
                }
            }
        }
        let limits = self
            .plan
            .limits
            .as_ref()
            .expect("limits configured")
            .clone();
        let mut digests = BTreeSet::new();
        for digest in [
            &self.candidate.binary_sha256,
            &self.candidate.manifest_sha256,
            &self.candidate.plan_sha256,
            &limits.setup_sha256,
            &limits.dataset_sha256,
            &self.drill.drill_sha256,
        ] {
            digests.insert(digest.clone());
        }
        {
            let series = self
                .evidence
                .verification
                .as_ref()
                .expect("verification configured");
            digests.insert(series.plan_sha256.clone());
            digests.insert(series.subject_sha256.clone());
            for report in &series.reports {
                digests.insert(report.results_sha256.clone());
                digests.insert(
                    series
                        .receipt_sha256(&self.evidence, report)
                        .expect("suite receipt"),
                );
            }
        }
        self.evidence.integrity.artifact_digests = digests.into_iter().collect();
    }

    pub fn set_logical(&mut self, logical: u64) {
        let files = build_drill_files(logical);
        let drill = drill_check(&files).expect("valid drill");
        self.drill_files = files;
        self.drill = drill;
        self.evidence.dataset.logical_retained_bytes = logical;
        self.refresh_receipts_and_artifacts();
    }

    pub fn report_mut(&mut self, name: &str) -> &mut SuiteReport {
        self.evidence
            .verification
            .as_mut()
            .expect("verification configured")
            .reports
            .iter_mut()
            .find(|report| report.name == name)
            .unwrap_or_else(|| panic!("missing suite report {name}"))
    }

    pub fn suite(&self, name: &str) -> Result<Vec<u8>, GoalError> {
        self.suites
            .get(name)
            .cloned()
            .ok_or_else(|| GoalError::NotFound(format!("missing suite {name}")))
    }

    pub fn review(&self) -> Result<Review, GoalError> {
        self.review_with(Some(&self.drill), Some(&self.evidence))
    }

    pub fn review_with(
        &self,
        drill: Option<&Drill>,
        evidence: Option<&Evidence>,
    ) -> Result<Review, GoalError> {
        self.candidate
            .review(&self.plan_raw, drill, evidence, |name| self.suite(name))
    }
}
