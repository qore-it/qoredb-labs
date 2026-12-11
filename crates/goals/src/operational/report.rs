use std::collections::BTreeMap;

use serde::Serialize;

use crate::GoalError;

use super::types::{CaseSpec, CaseVerdict, Label, VerificationReport};

#[derive(Clone, Debug, Serialize)]
pub struct DomainCounts {
    pub key: String,
    pub accepted: u64,
    pub semantic: u64,
    pub invalid: u64,
    pub missing: u64,
    pub duplicate: u64,
    pub unsupported: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CalibrationReport {
    pub schema: String,
    pub run_id: String,
    pub accepted: u64,
    pub semantic: u64,
    pub invalid: u64,
    pub missing: u64,
    pub duplicate: u64,
    pub unsupported: u64,
    pub per_domain: Vec<DomainCounts>,
    pub per_family: Vec<DomainCounts>,
    pub semantic_cases: Vec<CaseVerdict>,
}

pub fn calibration(report: &VerificationReport, cases: &[CaseSpec]) -> CalibrationReport {
    let verdicts: BTreeMap<&str, Label> = report
        .cases
        .iter()
        .map(|verdict| (verdict.case_id.as_str(), verdict.label))
        .collect();
    let mut per_domain = BTreeMap::<&str, DomainCounts>::new();
    let mut per_family = BTreeMap::<&str, DomainCounts>::new();
    for case in cases {
        let label = verdicts
            .get(case.case_id.as_str())
            .copied()
            .unwrap_or(Label::Missing);
        for (map, key) in [
            (&mut per_domain, case.domain.as_str()),
            (&mut per_family, case.family.as_str()),
        ] {
            let row = map.entry(key).or_insert_with(|| DomainCounts {
                key: key.into(),
                accepted: 0,
                semantic: 0,
                invalid: 0,
                missing: 0,
                duplicate: 0,
                unsupported: 0,
            });
            match label {
                Label::Accepted => row.accepted += 1,
                Label::Semantic => row.semantic += 1,
                Label::Invalid => row.invalid += 1,
                Label::Missing => row.missing += 1,
                Label::Duplicate => row.duplicate += 1,
                Label::Unsupported => row.unsupported += 1,
            }
        }
    }
    CalibrationReport {
        schema: "qoredb-operational/calibration/v1".into(),
        run_id: report.run_id.clone(),
        accepted: report.accepted,
        semantic: report.semantic,
        invalid: report.invalid,
        missing: report.missing,
        duplicate: report.duplicate,
        unsupported: report.unsupported,
        per_domain: per_domain.into_values().collect(),
        per_family: per_family.into_values().collect(),
        semantic_cases: report
            .cases
            .iter()
            .filter(|verdict| verdict.label == Label::Semantic)
            .cloned()
            .collect(),
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ArmSummary {
    pub accepted: u64,
    pub semantic: u64,
    pub invalid: u64,
    pub missing: u64,
    pub duplicate: u64,
    pub unsupported: u64,
    pub cost_usd: f64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub wall_ms: u64,
    pub cap_sum: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ComparisonReport {
    pub schema: String,
    pub baseline: ArmSummary,
    pub advisory: ArmSummary,
    pub baseline_only: u64,
    pub advisory_only: u64,
    pub both: u64,
    pub neither: u64,
    pub same_cap_sum: bool,
}

pub fn compare(
    baseline: &VerificationReport,
    advisory: &VerificationReport,
    baseline_receipt: &crate::reasoning::types::ReasoningReceipt,
    advisory_receipt: &crate::reasoning::types::ReasoningReceipt,
    cases: &[CaseSpec],
) -> Result<ComparisonReport, GoalError> {
    if baseline_receipt.refused || advisory_receipt.refused {
        return Err(GoalError::Invalid(
            "comparison refuses a refused receipt".into(),
        ));
    }
    if baseline_receipt.model != advisory_receipt.model
        || baseline_receipt.provider != advisory_receipt.provider
        || baseline_receipt.variant != advisory_receipt.variant
        || baseline_receipt.agent != advisory_receipt.agent
        || baseline_receipt.tool_steps != 0
        || advisory_receipt.tool_steps != 0
    {
        return Err(GoalError::Invalid(
            "arms do not share one tool-free responder configuration".into(),
        ));
    }
    if baseline_receipt.declared_output_cap != advisory_receipt.declared_output_cap {
        return Err(GoalError::Invalid(
            "arms do not share one declared generation cap".into(),
        ));
    }
    let baseline_map = label_map(baseline);
    let advisory_map = label_map(advisory);
    let (mut baseline_only, mut advisory_only, mut both, mut neither) = (0, 0, 0, 0);
    for case in cases {
        let b = *baseline_map
            .get(case.case_id.as_str())
            .unwrap_or(&Label::Missing);
        let a = *advisory_map
            .get(case.case_id.as_str())
            .unwrap_or(&Label::Missing);
        match (b == Label::Accepted, a == Label::Accepted) {
            (true, true) => both += 1,
            (true, false) => baseline_only += 1,
            (false, true) => advisory_only += 1,
            (false, false) => neither += 1,
        }
    }
    Ok(ComparisonReport {
        schema: "qoredb-operational/comparison/v1".into(),
        baseline: summarize(baseline, baseline_receipt),
        advisory: summarize(advisory, advisory_receipt),
        baseline_only,
        advisory_only,
        both,
        neither,
        same_cap_sum: baseline_receipt.declared_output_cap == advisory_receipt.declared_output_cap,
    })
}

fn summarize(
    report: &VerificationReport,
    receipt: &crate::reasoning::types::ReasoningReceipt,
) -> ArmSummary {
    ArmSummary {
        accepted: report.accepted,
        semantic: report.semantic,
        invalid: report.invalid,
        missing: report.missing,
        duplicate: report.duplicate,
        unsupported: report.unsupported,
        cost_usd: receipt.cost_usd_reported,
        input_tokens: receipt.tokens.input,
        output_tokens: receipt.tokens.output,
        reasoning_tokens: receipt.tokens.reasoning,
        wall_ms: receipt.wall_ms,
        cap_sum: receipt.declared_output_cap,
    }
}

fn label_map(report: &VerificationReport) -> BTreeMap<&str, Label> {
    report
        .cases
        .iter()
        .map(|verdict| (verdict.case_id.as_str(), verdict.label))
        .collect()
}
