//! Rule evaluation for declarative gate checks. Kept separate so the gate
//! type definition and the checklist matcher stay small.

use crate::evidence::Evidence;
use crate::gate::{CheckRule, CheckStatus};

pub(crate) fn evaluate_rule(
    rule: &CheckRule,
    evidence: &Evidence,
    struct_issues: &[String],
) -> (CheckStatus, String) {
    use CheckStatus::{Eligible, Missing, Refuted};
    match rule {
        CheckRule::EvidenceStructure => {
            if struct_issues.is_empty() {
                (Eligible, "record is structurally valid".into())
            } else {
                (Refuted, struct_issues.join("; "))
            }
        }
        CheckRule::MinimumLogicalRetainedBytes { bytes } => {
            if evidence.dataset.logical_retained_bytes >= *bytes {
                (
                    Eligible,
                    format!(
                        "{} logical retained bytes >= {bytes}",
                        evidence.dataset.logical_retained_bytes
                    ),
                )
            } else {
                (
                    Refuted,
                    format!(
                        "{} logical retained bytes < required {bytes}",
                        evidence.dataset.logical_retained_bytes
                    ),
                )
            }
        }
        CheckRule::DatasetReadOnly => {
            if evidence.dataset.read_only {
                (Eligible, "source copy is read-only".into())
            } else {
                (Refuted, "source copy is not read-only".into())
            }
        }
        CheckRule::SourceKindIn { allowed } => {
            if allowed.contains(&evidence.dataset.source_kind) {
                (
                    Eligible,
                    format!(
                        "source kind {} is allowed",
                        evidence.dataset.source_kind.as_str()
                    ),
                )
            } else {
                (
                    Refuted,
                    format!(
                        "source kind {} is not an acceptable qualification source",
                        evidence.dataset.source_kind.as_str()
                    ),
                )
            }
        }
        CheckRule::DatasetSemanticsComplete => {
            let missing = evidence.dataset.semantics.missing();
            if missing.is_empty() {
                (Eligible, "dataset semantics are fully declared".into())
            } else {
                (
                    Missing,
                    format!("undeclared dataset semantics: {}", missing.join(", ")),
                )
            }
        }
        CheckRule::RepresentativeReviewed => {
            if !evidence.dataset.representative_reviewed {
                (
                    Refuted,
                    "representativeness was not reviewed and approved".into(),
                )
            } else if evidence.dataset.review_note.trim().is_empty() {
                (Missing, "review note is empty".into())
            } else {
                (Eligible, "representativeness review is declared".into())
            }
        }
        CheckRule::AuditedRunner => {
            if evidence.runner.audited {
                (
                    Eligible,
                    format!(
                        "runner {} {} declares an audited channel",
                        evidence.runner.name, evidence.runner.version
                    ),
                )
            } else {
                (Refuted, "runner does not declare an audited channel".into())
            }
        }
        CheckRule::LabelProvenance => {
            if evidence.labels.is_empty() {
                (Missing, "no runner labels are present".into())
            } else {
                let issues = evidence.label_audit_issues();
                if issues.is_empty() {
                    (
                        Eligible,
                        format!("{} runner labels cover the holdout", evidence.labels.len()),
                    )
                } else {
                    (Refuted, issues.join("; "))
                }
            }
        }
        CheckRule::VerifiedSuite { name } => evidence.verified_suite(name),
        CheckRule::ModesInclude { modes } => {
            let missing: Vec<&str> = modes
                .iter()
                .filter(|mode| !evidence.has_mode(**mode))
                .map(|mode| mode.as_str())
                .collect();
            if missing.is_empty() {
                (Eligible, "all required run modes are present".into())
            } else {
                (
                    Missing,
                    format!("missing run modes: {}", missing.join(", ")),
                )
            }
        }
        CheckRule::ColdStateIn { allowed } => {
            if allowed.contains(&evidence.environment.cold_state) {
                (
                    Eligible,
                    format!(
                        "cold state {} is allowed",
                        evidence.environment.cold_state.as_str()
                    ),
                )
            } else {
                (
                    Refuted,
                    format!(
                        "cold state {} cannot support the required evidence",
                        evidence.environment.cold_state.as_str()
                    ),
                )
            }
        }
        CheckRule::FsSyncRequired => {
            if evidence.environment.fs_sync {
                (Eligible, "filesystem sync is honored".into())
            } else {
                (Refuted, "filesystem sync is not honored".into())
            }
        }
        CheckRule::MetricPresent { names } => {
            let missing: Vec<&str> = names
                .iter()
                .filter(|name| !evidence.metrics.contains_key(*name))
                .map(String::as_str)
                .collect();
            if missing.is_empty() {
                (Eligible, "all required metrics are present".into())
            } else {
                (Missing, format!("missing metrics: {}", missing.join(", ")))
            }
        }
        CheckRule::MetricUnit { name, unit } => match evidence.metric(name) {
            None => (Missing, format!("missing metric: {name}")),
            Some(metric) if metric.unit == *unit => {
                (Eligible, format!("{name} is measured in {unit}"))
            }
            Some(metric) => (
                Refuted,
                format!("{name} unit is {}, expected {unit}", metric.unit),
            ),
        },
        CheckRule::MinimumMetricValue { name, minimum } => match evidence.metric(name) {
            None => (Missing, format!("missing metric: {name}")),
            Some(metric) if metric.value >= *minimum => {
                (Eligible, format!("{name} = {} >= {minimum}", metric.value))
            }
            Some(metric) => (
                Refuted,
                format!("{name} = {} < required {minimum}", metric.value),
            ),
        },
        CheckRule::BoundSatisfied { names, direction } => {
            let mut missing = Vec::new();
            let mut refuted = Vec::new();
            for name in names {
                let (Some(metric), Some(bound)) =
                    (evidence.metric(name), evidence.bounds.get(name))
                else {
                    missing.push(name.as_str());
                    continue;
                };
                if let Some(expected) = direction
                    && bound.direction != *expected
                {
                    refuted.push(format!(
                        "{name} bound direction is {:?}, expected {expected:?}",
                        bound.direction
                    ));
                    continue;
                }
                if !metric.value.is_finite() {
                    refuted.push(format!("{name} measured value is not finite"));
                } else if !bound.satisfied_by(metric.value) {
                    refuted.push(format!(
                        "{name} = {} violates declared bound {}",
                        metric.value,
                        bound.describe()
                    ));
                }
            }
            if !refuted.is_empty() {
                (Refuted, refuted.join("; "))
            } else if !missing.is_empty() {
                (
                    Missing,
                    format!("missing metric/bound: {}", missing.join(", ")),
                )
            } else {
                (
                    Eligible,
                    "all measured values satisfy declared bounds".into(),
                )
            }
        }
        CheckRule::AccountingIncludes { categories } => {
            let missing: Vec<&str> = categories
                .iter()
                .filter(|category| !evidence.accounting.charged.contains(category))
                .map(String::as_str)
                .collect();
            if missing.is_empty() {
                (Eligible, "all required cost categories are charged".into())
            } else {
                (
                    Missing,
                    format!("uncharged cost categories: {}", missing.join(", ")),
                )
            }
        }
        CheckRule::IntegrityProfileDeclared => {
            let mut missing = Vec::new();
            if evidence.integrity.durability_profile.trim().is_empty() {
                missing.push("durability_profile");
            }
            if evidence.integrity.read_verification.trim().is_empty() {
                missing.push("read_verification");
            }
            if evidence.integrity.artifact_digests.is_empty() {
                missing.push("artifact_digests");
            }
            if missing.is_empty() {
                (Eligible, "integrity profile is declared".into())
            } else {
                (
                    Missing,
                    format!("undeclared integrity: {}", missing.join(", ")),
                )
            }
        }
        CheckRule::BackupRestoreVerified => {
            if evidence.integrity.backup_verified && evidence.integrity.restore_verified {
                (Eligible, "backup and restore are verified".into())
            } else {
                (
                    Refuted,
                    format!(
                        "backup_verified={}, restore_verified={}",
                        evidence.integrity.backup_verified, evidence.integrity.restore_verified
                    ),
                )
            }
        }
        CheckRule::BoundaryDeclared => {
            if evidence.boundary.qualified_profile.trim().is_empty() {
                (Missing, "qualified_profile is empty".into())
            } else if evidence.boundary.separate_failure_classes.is_empty() {
                (Missing, "separate_failure_classes is empty".into())
            } else {
                (Eligible, "qualification boundary is declared".into())
            }
        }
        CheckRule::CoverageDeclared => {
            if evidence.coverage.freshness.trim().is_empty() {
                (Missing, "freshness declaration is empty".into())
            } else if evidence.coverage.coverage.trim().is_empty() {
                (Missing, "coverage declaration is empty".into())
            } else {
                (Eligible, "freshness and coverage are declared".into())
            }
        }
        CheckRule::OutcomeAccountingComplete => {
            let issues = evidence.outcomes.validate();
            if !issues.is_empty() {
                (Refuted, issues.join("; "))
            } else if evidence.outcomes.attempted == 0 {
                (Refuted, "no attempted work is recorded".into())
            } else if evidence.outcomes.independently_accepted == 0 {
                (
                    Refuted,
                    "no independently accepted outcomes; cost per outcome is undefined".into(),
                )
            } else {
                (Eligible, "outcome accounting is complete".into())
            }
        }
        CheckRule::SafetyChecksInclude { names } => {
            let mut missing = Vec::new();
            let mut failed = Vec::new();
            for name in names {
                match evidence.safety_passed(name) {
                    None => missing.push(name.as_str()),
                    Some(false) => failed.push(name.as_str()),
                    Some(true) => {}
                }
            }
            if !failed.is_empty() {
                (
                    Refuted,
                    format!("failed safety checks: {}", failed.join(", ")),
                )
            } else if !missing.is_empty() {
                (
                    Missing,
                    format!("missing safety checks: {}", missing.join(", ")),
                )
            } else {
                (Eligible, "all required safety checks passed".into())
            }
        }
    }
}
