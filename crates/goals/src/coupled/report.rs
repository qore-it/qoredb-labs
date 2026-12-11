use serde::Serialize;

use crate::GoalError;

use super::types::{CaseSpec, CaseVerdict, Label, VerificationReport};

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
    pub semantic_cases: Vec<CaseVerdict>,
}

pub fn calibration(report: &VerificationReport) -> CalibrationReport {
    CalibrationReport {
        schema: "qoredb-coupled/calibration/v1".into(),
        run_id: report.run_id.clone(),
        accepted: report.accepted,
        semantic: report.semantic,
        invalid: report.invalid,
        missing: report.missing,
        duplicate: report.duplicate,
        unsupported: report.unsupported,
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
    pub guidance: ArmSummary,
    pub baseline_only: u64,
    pub guidance_only: u64,
    pub both: u64,
    pub neither: u64,
    pub same_cap_sum: bool,
}

pub fn compare(
    baseline: &VerificationReport,
    guidance: &VerificationReport,
    baseline_receipt: &crate::reasoning::types::ReasoningReceipt,
    guidance_receipt: &crate::reasoning::types::ReasoningReceipt,
    cases: &[CaseSpec],
) -> Result<ComparisonReport, GoalError> {
    if baseline_receipt.refused || guidance_receipt.refused {
        return Err(GoalError::Invalid(
            "comparison refuses a refused receipt".into(),
        ));
    }
    if baseline_receipt.model != guidance_receipt.model
        || baseline_receipt.provider != guidance_receipt.provider
        || baseline_receipt.variant != guidance_receipt.variant
        || baseline_receipt.agent != guidance_receipt.agent
        || baseline_receipt.tool_steps != 0
        || guidance_receipt.tool_steps != 0
    {
        return Err(GoalError::Invalid(
            "arms do not share one tool-free responder configuration".into(),
        ));
    }
    if baseline_receipt.declared_output_cap != guidance_receipt.declared_output_cap {
        return Err(GoalError::Invalid(
            "arms do not share one declared generation cap".into(),
        ));
    }
    let baseline_map = label_map(baseline);
    let guidance_map = label_map(guidance);
    let (mut baseline_only, mut guidance_only, mut both, mut neither) = (0, 0, 0, 0);
    for case in cases {
        let b = *baseline_map
            .get(case.case_id.as_str())
            .unwrap_or(&Label::Missing);
        let g = *guidance_map
            .get(case.case_id.as_str())
            .unwrap_or(&Label::Missing);
        match (b == Label::Accepted, g == Label::Accepted) {
            (true, true) => both += 1,
            (true, false) => baseline_only += 1,
            (false, true) => guidance_only += 1,
            (false, false) => neither += 1,
        }
    }
    Ok(ComparisonReport {
        schema: "qoredb-coupled/comparison/v1".into(),
        baseline: summarize(baseline, baseline_receipt),
        guidance: summarize(guidance, guidance_receipt),
        baseline_only,
        guidance_only,
        both,
        neither,
        same_cap_sum: baseline_receipt.declared_output_cap == guidance_receipt.declared_output_cap,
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

fn label_map(report: &VerificationReport) -> std::collections::BTreeMap<&str, Label> {
    report
        .cases
        .iter()
        .map(|verdict| (verdict.case_id.as_str(), verdict.label))
        .collect()
}
