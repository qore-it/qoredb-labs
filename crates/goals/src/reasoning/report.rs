use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::GoalError;
use crate::canonical::sha256_hex;

use super::run::{check_admitted, digest_shape};
use super::types::{
    BUDGET_SCHEMA, CaseSpec, CaseVerdict, Label, PLAN_SCHEMA, Phase, ReasoningReceipt,
    VerificationReport,
};

#[derive(Clone, Debug, Serialize)]
pub struct DomainCounts {
    pub domain: String,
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
    pub semantic_cases: Vec<CaseVerdict>,
}

pub fn calibration(report: &VerificationReport, cases: &[CaseSpec]) -> CalibrationReport {
    let by_domain: BTreeMap<&str, Vec<&CaseSpec>> = {
        let mut map: BTreeMap<&str, Vec<&CaseSpec>> = BTreeMap::new();
        for case in cases {
            map.entry(case.domain.as_str()).or_default().push(case);
        }
        map
    };
    let verdict_by_case: BTreeMap<&str, Label> = report
        .cases
        .iter()
        .map(|verdict| (verdict.case_id.as_str(), verdict.label))
        .collect();
    let per_domain = by_domain
        .into_iter()
        .map(|(domain, cases)| {
            let mut row = DomainCounts {
                domain: domain.into(),
                accepted: 0,
                semantic: 0,
                invalid: 0,
                missing: 0,
                duplicate: 0,
                unsupported: 0,
            };
            for case in cases {
                match verdict_by_case.get(case.case_id.as_str()) {
                    Some(Label::Accepted) => row.accepted += 1,
                    Some(Label::Semantic) => row.semantic += 1,
                    Some(Label::Invalid) => row.invalid += 1,
                    Some(Label::Missing) => row.missing += 1,
                    Some(Label::Duplicate) => row.duplicate += 1,
                    Some(Label::Unsupported) => row.unsupported += 1,
                    None => row.missing += 1,
                }
            }
            row
        })
        .collect();
    CalibrationReport {
        schema: "qoredb-reasoning/calibration/v1".into(),
        run_id: report.run_id.clone(),
        accepted: report.accepted,
        semantic: report.semantic,
        invalid: report.invalid,
        missing: report.missing,
        duplicate: report.duplicate,
        unsupported: report.unsupported,
        per_domain,
        semantic_cases: report
            .cases
            .iter()
            .filter(|verdict| verdict.label == Label::Semantic)
            .cloned()
            .collect(),
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetProbe {
    pub cap_tokens: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub finish: String,
    pub refused: bool,
    pub config_sha256: String,
    pub raw_sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetEvidence {
    pub schema: String,
    pub field: String,
    pub generation_scope: String,
    pub prompt_input_separate: bool,
    pub enforced: bool,
    pub probes: Vec<BudgetProbe>,
}

impl BudgetEvidence {
    pub fn check(&self) -> Result<(), GoalError> {
        if self.schema != BUDGET_SCHEMA {
            return Err(GoalError::Invalid("budget evidence schema mismatch".into()));
        }
        if self.field != "limit.output" || !self.enforced {
            return Err(GoalError::Invalid(
                "budget evidence does not prove an enforced limit.output".into(),
            ));
        }
        if self.generation_scope != "reasoning+completion" || !self.prompt_input_separate {
            return Err(GoalError::Invalid(
                "budget evidence does not separate generation from prompt input".into(),
            ));
        }
        if self.probes.is_empty() {
            return Err(GoalError::Invalid("budget evidence has no probes".into()));
        }
        if self.probes.iter().any(|probe| {
            probe.cap_tokens == 0
                || !digest_shape(&probe.config_sha256)
                || !digest_shape(&probe.raw_sha256)
                || probe
                    .output_tokens
                    .checked_add(probe.reasoning_tokens)
                    .is_none_or(|total| total > probe.cap_tokens)
        }) {
            return Err(GoalError::Invalid(
                "invalid probe digest or generation-cap accounting".into(),
            ));
        }
        let truncated = self.probes.iter().any(|probe| {
            probe.refused
                && probe.finish == "length"
                && probe.input_tokens > probe.cap_tokens
                && probe.output_tokens.checked_add(probe.reasoning_tokens) == Some(probe.cap_tokens)
        });
        let completed = self
            .probes
            .iter()
            .any(|probe| !probe.refused && probe.finish == "stop");
        if !truncated || !completed {
            return Err(GoalError::Invalid(
                "budget evidence needs both a truncated over-cap probe and a completed under-cap probe"
                    .into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct MatchedPlan {
    pub schema: String,
    pub model: String,
    pub variant: String,
    pub single_cap: u64,
    pub draft_cap: u64,
    pub review_cap: u64,
    pub single_total_cap: u64,
    pub draft_review_total_cap: u64,
    pub equal_cap_sum: bool,
    pub budget_evidence_digest: String,
}

#[allow(clippy::too_many_arguments)]
pub fn plan(
    evidence: &BudgetEvidence,
    evidence_bytes: &[u8],
    model: &str,
    variant: &str,
    single_cap: u64,
    draft_cap: u64,
    review_cap: u64,
) -> Result<MatchedPlan, GoalError> {
    evidence.check()?;
    if single_cap == 0 || draft_cap == 0 || review_cap == 0 {
        return Err(GoalError::Invalid("caps must be positive".into()));
    }
    if draft_cap.checked_add(review_cap) != Some(single_cap) {
        return Err(GoalError::Invalid(
            "single-pass cap must equal the draft+review cap sum".into(),
        ));
    }
    Ok(MatchedPlan {
        schema: PLAN_SCHEMA.into(),
        model: model.into(),
        variant: variant.into(),
        single_cap,
        draft_cap,
        review_cap,
        single_total_cap: single_cap,
        draft_review_total_cap: draft_cap + review_cap,
        equal_cap_sum: true,
        budget_evidence_digest: sha256_hex(evidence_bytes),
    })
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
    pub calls: u64,
    pub cap_sum: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PairedCase {
    pub case_id: String,
    pub single: Label,
    pub review: Label,
}

#[derive(Clone, Debug, Serialize)]
pub struct MatchedReport {
    pub schema: String,
    pub single: ArmSummary,
    pub review: ArmSummary,
    pub paired: Vec<PairedCase>,
    pub single_only: u64,
    pub review_only: u64,
    pub both: u64,
    pub neither: u64,
    pub cap_sums_equal: bool,
}

pub fn matched(
    single_report: &VerificationReport,
    review_report: &VerificationReport,
    single_receipts: &[ReasoningReceipt],
    review_receipts: &[ReasoningReceipt],
    cases: &[CaseSpec],
) -> Result<MatchedReport, GoalError> {
    check_receipt_set(single_receipts, review_receipts)?;
    if single_report.run_id != single_receipts[0].run_id
        || review_report.run_id != review_receipts[1].run_id
    {
        return Err(GoalError::Invalid(
            "verified labels do not bind the receipt run".into(),
        ));
    }
    let single = summarize(single_report, single_receipts)?;
    let review = summarize(review_report, review_receipts)?;
    if single.cap_sum != review.cap_sum {
        return Err(GoalError::Invalid(
            "matched arms do not share one admissible cap sum".into(),
        ));
    }
    let single_map = label_map(single_report);
    let review_map = label_map(review_report);
    let mut paired = Vec::new();
    let (mut single_only, mut review_only, mut both, mut neither) = (0, 0, 0, 0);
    for case in cases {
        let s = *single_map
            .get(case.case_id.as_str())
            .unwrap_or(&Label::Missing);
        let r = *review_map
            .get(case.case_id.as_str())
            .unwrap_or(&Label::Missing);
        match (s == Label::Accepted, r == Label::Accepted) {
            (true, true) => both += 1,
            (true, false) => single_only += 1,
            (false, true) => review_only += 1,
            (false, false) => neither += 1,
        }
        paired.push(PairedCase {
            case_id: case.case_id.clone(),
            single: s,
            review: r,
        });
    }
    Ok(MatchedReport {
        schema: "qoredb-reasoning/matched/v1".into(),
        cap_sums_equal: single.cap_sum == review.cap_sum,
        single,
        review,
        paired,
        single_only,
        review_only,
        both,
        neither,
    })
}

fn check_receipt_set(
    single: &[ReasoningReceipt],
    review: &[ReasoningReceipt],
) -> Result<(), GoalError> {
    if single.len() != 1 || single[0].phase != Phase::Single {
        return Err(GoalError::Invalid(
            "single arm must have exactly one single-phase receipt".into(),
        ));
    }
    if review.len() != 2 || review[0].phase != Phase::Draft || review[1].phase != Phase::Review {
        return Err(GoalError::Invalid(
            "draft/review arm must have one draft and one review receipt".into(),
        ));
    }
    let all: Vec<&ReasoningReceipt> = single.iter().chain(review.iter()).collect();
    if all.iter().any(|receipt| receipt.refused) {
        return Err(GoalError::Invalid(
            "matched summarization refuses a refused receipt".into(),
        ));
    }
    let first = all[0];
    if all.iter().any(|receipt| {
        receipt.provider != first.provider
            || receipt.model != first.model
            || receipt.variant != first.variant
            || receipt.agent != first.agent
            || receipt.run_id != first.run_id
    }) {
        return Err(GoalError::Invalid(
            "matched receipts do not share one responder configuration".into(),
        ));
    }
    let mut sessions = std::collections::BTreeSet::new();
    for receipt in &all {
        check_admitted(receipt)?;
        if receipt.session.trim().is_empty() || !sessions.insert(receipt.session.as_str()) {
            return Err(GoalError::Invalid(
                "matched receipts need unique nonempty sessions".into(),
            ));
        }
    }
    if review[0].config_sha256 != review[1].config_sha256 {
        return Err(GoalError::Invalid(
            "draft and review receipts used different command configs".into(),
        ));
    }
    if single[0].prompt_sha256 != review[0].prompt_sha256
        || single[0].prompt_bytes != review[0].prompt_bytes
    {
        return Err(GoalError::Invalid(
            "single and draft did not start with the same prompt".into(),
        ));
    }
    Ok(())
}

fn summarize(
    report: &VerificationReport,
    receipts: &[ReasoningReceipt],
) -> Result<ArmSummary, GoalError> {
    let mut cost = 0.0;
    let mut input = 0;
    let mut output = 0;
    let mut reasoning = 0;
    let mut wall = 0;
    let mut cap_sum = 0;
    for receipt in receipts {
        if receipt.refused {
            return Err(GoalError::Invalid(
                "matched summarization refuses a refused receipt".into(),
            ));
        }
        cost += receipt.cost_usd_reported;
        input = checked_total(input, receipt.tokens.input)?;
        output = checked_total(output, receipt.tokens.output)?;
        reasoning = checked_total(reasoning, receipt.tokens.reasoning)?;
        wall = checked_total(wall, receipt.wall_ms)?;
        cap_sum = checked_total(cap_sum, receipt.declared_output_cap)?;
    }
    Ok(ArmSummary {
        accepted: report.accepted,
        semantic: report.semantic,
        invalid: report.invalid,
        missing: report.missing,
        duplicate: report.duplicate,
        unsupported: report.unsupported,
        cost_usd: cost,
        input_tokens: input,
        output_tokens: output,
        reasoning_tokens: reasoning,
        wall_ms: wall,
        calls: receipts.len() as u64,
        cap_sum,
    })
}

fn checked_total(total: u64, value: u64) -> Result<u64, GoalError> {
    total
        .checked_add(value)
        .ok_or_else(|| GoalError::Invalid("matched accounting overflow".into()))
}

fn label_map(report: &VerificationReport) -> BTreeMap<&str, Label> {
    report
        .cases
        .iter()
        .map(|verdict| (verdict.case_id.as_str(), verdict.label))
        .collect()
}
