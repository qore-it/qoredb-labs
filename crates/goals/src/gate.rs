//! Portable gate evaluation. A gate is a declarative checklist over an
//! observation; each requirement is Missing, Refuted or Eligible. A complete
//! checklist makes a record eligible for review, not an accepted goal.

use serde::{Deserialize, Serialize};

use crate::GoalError;
use crate::canonical::digest_of;
use crate::evidence::{BoundDirection, ColdState, Evidence, RunMode, SourceKind};
use crate::gate_eval::evaluate_rule;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Missing,
    Refuted,
    Eligible,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AssessmentOutcome {
    EligibleForReview,
    Incomplete,
    Refuted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CheckRule {
    EvidenceStructure,
    MinimumLogicalRetainedBytes {
        bytes: u64,
    },
    DatasetReadOnly,
    SourceKindIn {
        allowed: Vec<SourceKind>,
    },
    DatasetSemanticsComplete,
    RepresentativeReviewed,
    AuditedRunner,
    LabelProvenance,
    VerifiedSuite {
        name: String,
    },
    ModesInclude {
        modes: Vec<RunMode>,
    },
    ColdStateIn {
        allowed: Vec<ColdState>,
    },
    FsSyncRequired,
    MetricPresent {
        names: Vec<String>,
    },
    MetricUnit {
        name: String,
        unit: String,
    },
    MinimumMetricValue {
        name: String,
        minimum: f64,
    },
    BoundSatisfied {
        names: Vec<String>,
        #[serde(default)]
        direction: Option<BoundDirection>,
    },
    AccountingIncludes {
        categories: Vec<String>,
    },
    IntegrityProfileDeclared,
    BackupRestoreVerified,
    BoundaryDeclared,
    CoverageDeclared,
    OutcomeAccountingComplete,
    SafetyChecksInclude {
        names: Vec<String>,
    },
}

impl CheckRule {
    pub fn label(&self) -> &'static str {
        use CheckRule::*;
        match self {
            EvidenceStructure => "structurally valid",
            MinimumLogicalRetainedBytes { .. } => "logical byte floor",
            DatasetReadOnly => "read-only source",
            SourceKindIn { .. } => "allowed source kind",
            DatasetSemanticsComplete => "dataset semantics",
            RepresentativeReviewed => "representativeness review",
            AuditedRunner => "audited runner",
            LabelProvenance => "runner label provenance",
            VerifiedSuite { .. } => "complete, run-bound verifier suite",
            ModesInclude { .. } => "required run modes",
            ColdStateIn { .. } => "cold or mixed state",
            FsSyncRequired => "filesystem sync",
            MetricPresent { .. } => "metric presence",
            MetricUnit { .. } => "metric unit",
            MinimumMetricValue { .. } => "minimum metric value",
            BoundSatisfied { .. } => "declared bound",
            AccountingIncludes { .. } => "cost categories",
            IntegrityProfileDeclared => "integrity profile",
            BackupRestoreVerified => "backup and restore verified",
            BoundaryDeclared => "qualification boundary",
            CoverageDeclared => "freshness and coverage",
            OutcomeAccountingComplete => "outcome accounting",
            SafetyChecksInclude { .. } => "safety checks",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GateCheck {
    pub id: String,
    pub title: String,
    pub mandatory: bool,
    pub rule: CheckRule,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GateSpec {
    pub domain: String,
    pub version: String,
    pub checks: Vec<GateCheck>,
}

impl GateSpec {
    pub fn id(&self) -> String {
        format!("{}.{}", self.domain, self.version)
    }

    pub fn validate(&self) -> Result<(), GoalError> {
        crate::model::validate_token("gate domain", &self.domain)?;
        crate::model::validate_token("gate version", &self.version)?;
        if !self.checks.iter().any(|check| check.mandatory) {
            return Err(GoalError::Invalid("gate has no mandatory checks".into()));
        }
        let mut seen = std::collections::BTreeSet::new();
        for check in &self.checks {
            if check.id.trim().is_empty() || check.title.trim().is_empty() {
                return Err(GoalError::Invalid("gate check id/title empty".into()));
            }
            if !seen.insert(&check.id) {
                return Err(GoalError::Invalid(format!(
                    "duplicate gate check id {}",
                    check.id
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CheckResult {
    pub id: String,
    pub title: String,
    pub mandatory: bool,
    pub status: CheckStatus,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Assessment {
    pub gate: String,
    pub gate_digest: String,
    pub evidence_run: String,
    pub evidence_digest: String,
    pub outcome: AssessmentOutcome,
    pub checks: Vec<CheckResult>,
    pub missing: usize,
    pub refuted: usize,
    pub eligible: usize,
}

impl Assessment {
    pub fn eligible_for_review(&self) -> bool {
        self.outcome == AssessmentOutcome::EligibleForReview
    }

    pub fn failures(&self) -> impl Iterator<Item = &CheckResult> {
        self.checks
            .iter()
            .filter(|check| check.status != CheckStatus::Eligible)
    }
}

pub fn evaluate(spec: &GateSpec, evidence: &Evidence) -> Result<Assessment, GoalError> {
    spec.validate()?;
    let struct_issues = evidence.validate();
    let mut checks = Vec::with_capacity(spec.checks.len());
    for check in &spec.checks {
        let (status, detail) = evaluate_rule(&check.rule, evidence, &struct_issues);
        checks.push(CheckResult {
            id: check.id.clone(),
            title: check.title.clone(),
            mandatory: check.mandatory,
            status,
            detail,
        });
    }
    let mandatory = checks.iter().filter(|check| check.mandatory);
    let missing = checks
        .iter()
        .filter(|check| check.status == CheckStatus::Missing)
        .count();
    let refuted = checks
        .iter()
        .filter(|check| check.status == CheckStatus::Refuted)
        .count();
    let eligible = checks
        .iter()
        .filter(|check| check.status == CheckStatus::Eligible)
        .count();
    let outcome = if !struct_issues.is_empty()
        || mandatory
            .clone()
            .any(|check| check.status == CheckStatus::Refuted)
    {
        AssessmentOutcome::Refuted
    } else if mandatory
        .clone()
        .any(|check| check.status == CheckStatus::Missing)
    {
        AssessmentOutcome::Incomplete
    } else {
        AssessmentOutcome::EligibleForReview
    };
    Ok(Assessment {
        gate: spec.id(),
        gate_digest: digest_of(spec)?,
        evidence_run: evidence.run_id.clone(),
        evidence_digest: digest_of(evidence)?,
        outcome,
        checks,
        missing,
        refuted,
        eligible,
    })
}
