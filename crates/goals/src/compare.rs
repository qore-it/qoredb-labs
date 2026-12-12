//! Portable champion/challenger comparison. Model nominations are inputs; the
//! comparison only trusts audited observations, and promotion requires a fresh
//! holdout gain plus no safety, integrity or cost regression.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::evidence::Evidence;
use crate::gate::Assessment;
use crate::model::{Direction, Nomination, TaskKey};

mod metrics;
pub use metrics::VERIFIED_CASE_FRACTION;
use metrics::{cost_within_policy, holdout_metric};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PromotionPolicy {
    /// Metric compared on the common holdout.
    pub holdout_metric: String,
    /// Whether higher or lower values of `holdout_metric` are better.
    pub holdout_direction: Direction,
    /// Improvement required in the direction above. Must also be strictly positive.
    pub min_holdout_gain: f64,
    /// Allowed increase in cost per independently accepted outcome, in permille.
    pub max_cost_increase_permille: u32,
    /// Minimum logical evidence bytes for a promotion.
    pub minimum_evidence_bytes: u64,
    pub require_non_screen: bool,
    pub require_audited_runner: bool,
    pub require_accepted_assessment: bool,
    pub required_safety_checks: Vec<String>,
}

impl PromotionPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.holdout_metric.trim().is_empty() {
            return Err("holdout_metric must be non-empty".into());
        }
        if !self.min_holdout_gain.is_finite() || self.min_holdout_gain < 0.0 {
            return Err("min_holdout_gain must be finite and >= 0".into());
        }
        Ok(())
    }
}

/// Archive-derived memory made available to one round.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RoundContext {
    /// Case digests seen in earlier training plans.
    pub training_exposure: BTreeSet<String>,
    /// Holdout snapshot digests used by any archived run.
    pub used_holdout_snapshots: BTreeSet<String>,
    /// Holdout case digests used by any archived run.
    pub used_holdout_cases: BTreeSet<String>,
    /// Run id to task key, for validating nominated memory references.
    pub known_runs: BTreeMap<String, TaskKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Violation {
    pub code: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ComparisonReport {
    pub holdout_metric: String,
    pub required_gain: f64,
    pub incumbent_score: Option<f64>,
    pub challenger_score: Option<f64>,
    pub holdout_gain: Option<f64>,
    pub incumbent_cost_per_outcome: Option<f64>,
    pub challenger_cost_per_outcome: Option<f64>,
    pub cost_ratio_permille: Option<f64>,
    pub violations: Vec<Violation>,
}

impl ComparisonReport {
    pub fn promotable(&self) -> bool {
        self.violations.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub promoted: bool,
    pub reasons: Vec<String>,
}

pub fn compare(
    nomination: &Nomination,
    incumbent: &Evidence,
    challenger: &Evidence,
    incumbent_assessment: &Assessment,
    challenger_assessment: &Assessment,
    context: &RoundContext,
    policy: &PromotionPolicy,
) -> ComparisonReport {
    let mut violations = Vec::new();
    let mut violation = |code: &str, detail: String| {
        violations.push(Violation {
            code: code.into(),
            detail,
        });
    };

    if let Err(error) = nomination.validate() {
        violation("nomination_invalid", error.to_string());
    }
    if nomination.task != incumbent.task || nomination.task != challenger.task {
        violation(
            "task_mismatch",
            format!(
                "nomination {}, incumbent {}, challenger {}",
                nomination.task.slug(),
                incumbent.task.slug(),
                challenger.task.slug()
            ),
        );
    }
    if challenger.nomination_id.as_deref() != Some(nomination.id.as_str()) {
        violation(
            "nomination_mismatch",
            "challenger evidence is not bound to this nomination".into(),
        );
    }

    if policy.require_audited_runner {
        for (role, evidence) in [("incumbent", incumbent), ("challenger", challenger)] {
            if !evidence.runner.audited {
                violation(
                    "runner_not_audited",
                    format!("{role} runner does not declare an audited channel"),
                );
            }
        }
    }

    for (role, evidence) in [("incumbent", incumbent), ("challenger", challenger)] {
        if let Some(design) = &nomination.change.architecture
            && (!evidence
                .integrity
                .artifact_digests
                .contains(&design.plan_sha256)
                || evidence
                    .verification
                    .as_ref()
                    .is_some_and(|series| series.plan_sha256 != design.plan_sha256))
        {
            violation(
                "architecture_plan_mismatch",
                format!("{role} did not use the nominated comparison plan"),
            );
        }
        if policy.require_non_screen
            && evidence.dataset.source_kind == crate::evidence::SourceKind::SyntheticScreen
        {
            violation(
                "synthetic_screen",
                format!("{role} evidence is a synthetic screen; it cannot be promoted"),
            );
        }
        if evidence.dataset.logical_retained_bytes < policy.minimum_evidence_bytes {
            violation(
                "below_minimum_evidence",
                format!(
                    "{role} has {} logical bytes, below promotion floor {}",
                    evidence.dataset.logical_retained_bytes, policy.minimum_evidence_bytes
                ),
            );
        }
    }

    if incumbent.environment != challenger.environment || incumbent.runner != challenger.runner {
        violation(
            "environment_mismatch",
            "host, run profile, cold state, sync or evaluator identity differs".into(),
        );
    }
    if incumbent.dataset.digest != challenger.dataset.digest {
        violation(
            "dataset_mismatch",
            "incumbent and challenger used different dataset snapshots".into(),
        );
    }
    if incumbent.dataset.logical_retained_bytes != challenger.dataset.logical_retained_bytes {
        violation(
            "dataset_mismatch",
            "incumbent and challenger used different logical byte counts".into(),
        );
    }
    if incumbent.integrity.durability_profile != challenger.integrity.durability_profile
        || incumbent.integrity.read_verification != challenger.integrity.read_verification
        || incumbent.boundary != challenger.boundary
        || incumbent.coverage != challenger.coverage
        || incumbent.bounds != challenger.bounds
        || !incumbent.same_verification_plan(challenger)
    {
        violation(
            "scope_mismatch",
            "durability, read integrity, coverage, failure profile, verification plan or bounds differ"
                .into(),
        );
    }
    if incumbent.holdout.snapshot_digest != challenger.holdout.snapshot_digest {
        violation(
            "holdout_snapshot_mismatch",
            "incumbent and challenger did not use the same holdout snapshot".into(),
        );
    }
    let incumbent_cases: BTreeSet<&str> = incumbent
        .holdout
        .case_digests
        .iter()
        .map(String::as_str)
        .collect();
    let challenger_cases: BTreeSet<&str> = challenger
        .holdout
        .case_digests
        .iter()
        .map(String::as_str)
        .collect();
    if incumbent_cases != challenger_cases {
        violation(
            "holdout_cases_mismatch",
            "incumbent and challenger holdout case sets differ".into(),
        );
    }
    let declared_holdout: BTreeSet<&str> = nomination
        .holdout_case_digests
        .iter()
        .map(String::as_str)
        .collect();
    if declared_holdout != challenger_cases {
        violation(
            "nomination_holdout_mismatch",
            "runner holdout cases differ from the nomination's declared holdout".into(),
        );
    }

    for (role, evidence) in [("incumbent", incumbent), ("challenger", challenger)] {
        for issue in evidence.label_audit_issues() {
            violation("label_provenance", format!("{role}: {issue}"));
        }
    }

    if context
        .used_holdout_snapshots
        .contains(&challenger.holdout.snapshot_digest)
    {
        violation(
            "holdout_not_fresh",
            "holdout snapshot was already used by an archived run".into(),
        );
    }
    for case in challenger_cases.iter() {
        if context.used_holdout_cases.contains(*case) {
            violation(
                "holdout_cases_not_fresh",
                format!("holdout case {case} was already used by an archived run"),
            );
        }
    }

    let mut exposed = context.training_exposure.clone();
    exposed.extend(nomination.training_case_digests.iter().cloned());
    for case in challenger_cases.iter() {
        if exposed.contains(*case) {
            violation(
                "training_overlap",
                format!("holdout case {case} appears in training exposure"),
            );
        }
    }
    for case in nomination.holdout_case_digests.iter() {
        if exposed.contains(case.as_str()) {
            violation(
                "training_overlap",
                format!("declared holdout case {case} appears in training exposure"),
            );
        }
    }

    for run_id in &nomination.memory_run_ids {
        match context.known_runs.get(run_id) {
            None => violation(
                "unknown_memory_run",
                format!("memory run {run_id} is not in the archive"),
            ),
            Some(task) if *task != nomination.task => violation(
                "memory_task_mismatch",
                format!("memory run {run_id} belongs to {}", task.slug()),
            ),
            Some(_) => {}
        }
    }

    let mut incumbent_score = None;
    let mut challenger_score = None;
    let mut holdout_gain = None;
    match (
        holdout_metric(incumbent, &policy.holdout_metric),
        holdout_metric(challenger, &policy.holdout_metric),
    ) {
        (Some(left), Some(right)) => {
            if left.unit != right.unit {
                violation(
                    "metric_unit_mismatch",
                    format!(
                        "{} units differ: {} vs {}",
                        policy.holdout_metric, left.unit, right.unit
                    ),
                );
            } else if !left.value.is_finite() || !right.value.is_finite() {
                violation(
                    "metric_not_finite",
                    format!("{} contains a non-finite value", policy.holdout_metric),
                );
            } else {
                incumbent_score = Some(left.value);
                challenger_score = Some(right.value);
                let improvement = match policy.holdout_direction {
                    Direction::Up => right.value - left.value,
                    Direction::Down => left.value - right.value,
                };
                if !improvement.is_finite() {
                    violation("gain_not_finite", "holdout gain is not finite".into());
                } else if improvement <= 0.0 || improvement < policy.min_holdout_gain {
                    violation(
                        "holdout_not_improved",
                        format!(
                            "improvement {improvement} is below required {} and must be positive",
                            policy.min_holdout_gain
                        ),
                    );
                }
                holdout_gain = improvement.is_finite().then_some(improvement);
            }
        }
        _ => violation(
            "metric_missing",
            format!(
                "{} is missing from one or both observations",
                policy.holdout_metric
            ),
        ),
    }

    let incumbent_cost_issues = incumbent.outcomes.validate();
    let challenger_cost_issues = challenger.outcomes.validate();
    if !incumbent_cost_issues.is_empty() || !challenger_cost_issues.is_empty() {
        violation(
            "outcome_accounting",
            format!(
                "incumbent issues [{}], challenger issues [{}]",
                incumbent_cost_issues.join("; "),
                challenger_cost_issues.join("; ")
            ),
        );
    } else if incumbent.outcomes.independently_accepted == 0
        || challenger.outcomes.independently_accepted == 0
    {
        violation(
            "outcome_accounting",
            "cost per independently accepted outcome requires a positive denominator".into(),
        );
    } else {
        match cost_within_policy(&incumbent.outcomes, &challenger.outcomes, policy) {
            Some(true) => {}
            Some(false) => violation(
                "cost_per_outcome_worse",
                format!(
                    "challenger cost per accepted outcome is worse than incumbent beyond {} permille",
                    policy.max_cost_increase_permille
                ),
            ),
            None => violation(
                "cost_arithmetic_overflow",
                "cost comparison overflowed integer arithmetic".into(),
            ),
        }
    }

    for name in &policy.required_safety_checks {
        let incumbent_passed = incumbent.safety_passed(name);
        let challenger_passed = challenger.safety_passed(name);
        match (incumbent_passed, challenger_passed) {
            (_, Some(true)) => {}
            (Some(true), Some(false)) => violation(
                "safety_regression",
                format!("safety check {name} passed for incumbent but failed for challenger"),
            ),
            (_, Some(false)) => violation(
                "safety_failed",
                format!("safety check {name} failed for challenger"),
            ),
            (_, None) => violation(
                "safety_missing",
                format!("safety check {name} is missing from challenger evidence"),
            ),
        }
    }

    if policy.require_accepted_assessment {
        if !incumbent_assessment.eligible_for_review() {
            violation(
                "incumbent_gate_not_accepted",
                gate_failure_detail(incumbent_assessment),
            );
        }
        if !challenger_assessment.eligible_for_review() {
            violation(
                "challenger_gate_not_accepted",
                gate_failure_detail(challenger_assessment),
            );
        }
    }

    let incumbent_cost_per_outcome = incumbent.outcomes.cost_per_outcome();
    let challenger_cost_per_outcome = challenger.outcomes.cost_per_outcome();
    let cost_ratio_permille = match (incumbent_cost_per_outcome, challenger_cost_per_outcome) {
        (Some(left), Some(right)) if left > 0.0 => Some(right / left * 1000.0),
        (Some(left), Some(right)) if left == 0.0 && right == 0.0 => Some(1000.0),
        _ => None,
    };

    ComparisonReport {
        holdout_metric: policy.holdout_metric.clone(),
        required_gain: policy.min_holdout_gain,
        incumbent_score,
        challenger_score,
        holdout_gain,
        incumbent_cost_per_outcome,
        challenger_cost_per_outcome,
        cost_ratio_permille,
        violations,
    }
}

pub fn decide(report: &ComparisonReport) -> Decision {
    if report.promotable() {
        let mut reasons = vec![format!(
            "held-out metric {} changed {:.6} -> {:.6} (improvement {:.6}), required {:.6}",
            report.holdout_metric,
            report.incumbent_score.unwrap_or_default(),
            report.challenger_score.unwrap_or_default(),
            report.holdout_gain.unwrap_or_default(),
            report.required_gain
        )];
        if let (Some(before), Some(after)) = (
            report.incumbent_cost_per_outcome,
            report.challenger_cost_per_outcome,
        ) {
            reasons.push(format!(
                "cost per independently accepted outcome changed {before:.3} -> {after:.3} micro-USD"
            ));
        }
        reasons.push("required safety checks passed; observations are comparable".into());
        Decision {
            promoted: true,
            reasons,
        }
    } else {
        Decision {
            promoted: false,
            reasons: report
                .violations
                .iter()
                .map(|violation| format!("{}: {}", violation.code, violation.detail))
                .collect(),
        }
    }
}

fn gate_failure_detail(assessment: &Assessment) -> String {
    let failures: Vec<String> = assessment
        .failures()
        .map(|check| format!("{}={:?}", check.id, check.status))
        .collect();
    format!(
        "assessment {} is {:?}: {}",
        assessment.gate,
        assessment.outcome,
        failures.join(", ")
    )
}
