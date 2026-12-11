use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::GoalError;
use crate::canonical::{digest_of, sha256_hex};
use crate::replay::ReplayAnswers;
use crate::retrieval_pilot::{Arm, PacketManifest, audit_pair, context_for};

use super::super::plan::validate_plan;
use super::super::run::{parse_run_stream, receipt_dir};
use super::super::{PlanStep, RECEIPT_SCHEMA, RepeatPlan, UsageReceipt};
use super::{ReceiptData, ReceiptMap, ScoreInput};

pub(super) fn check_binding(input: &ScoreInput<'_>) -> Result<(), GoalError> {
    if digest_of(input.baseline_manifest).map_err(GoalError::from)?
        != input.plan.baseline_manifest_digest
        || digest_of(input.utility_manifest).map_err(GoalError::from)?
            != input.plan.utility_manifest_digest
    {
        return Err(GoalError::Invalid(
            "plan does not bind the supplied manifests".into(),
        ));
    }
    let report = audit_pair(input.baseline_manifest, input.utility_manifest)?;
    if !report.passed() {
        let failed: Vec<String> = report
            .failures()
            .map(|check| format!("{}: {}", check.name, check.detail))
            .collect();
        return Err(GoalError::Invalid(format!(
            "pair audit failed: {}",
            failed.join("; ")
        )));
    }
    if input.plan.repeats != input.plan.order.len() {
        return Err(GoalError::Invalid(
            "plan repeat count does not match its declared order".into(),
        ));
    }
    check_step_coverage(input.plan)
}

/// Strict vector contract shared by execution and offline scoring.
pub(crate) fn check_step_coverage(plan: &RepeatPlan) -> Result<(), GoalError> {
    validate_plan(plan)
}

pub(super) fn load_receipts(input: &ScoreInput<'_>) -> Result<(ReceiptMap, ReceiptMap), GoalError> {
    let mut baseline = BTreeMap::new();
    let mut utility = BTreeMap::new();
    let mut session_list = Vec::new();
    for step in &input.plan.steps {
        let dir = receipt_dir(input.lab, step);
        let usage: UsageReceipt = read_json(&dir.join("usage.json"))?;
        validate_receipt(input.plan, step, &usage, &dir)?;
        session_list.push(usage.session.clone());
        let answers_bytes = std::fs::read(dir.join("answers.json"))?;
        if answers_bytes.len() as u64 != usage.output_bytes
            || sha256_hex(&answers_bytes) != usage.output_sha256
        {
            return Err(GoalError::Invalid(format!(
                "answers file for position {} does not match its receipt",
                step.position
            )));
        }
        let answers: ReplayAnswers = serde_json::from_slice(&answers_bytes)
            .map_err(|error| GoalError::Invalid(format!("answers: {error}")))?;
        let reference = match step.arm {
            Arm::Baseline => input.baseline_reference,
            Arm::Utility => input.utility_reference,
        };
        let manifest = match step.arm {
            Arm::Baseline => input.baseline_manifest,
            Arm::Utility => input.utility_manifest,
        };
        let expected: Vec<String> = manifest
            .cases
            .iter()
            .map(|case| case.case_id.clone())
            .collect();
        check_answer_set(&answers, &expected)?;
        let evidence = verify_answers(reference, &answers_bytes, step, &usage, manifest)?;
        let labels: BTreeMap<&str, &str> = evidence
            .labels
            .iter()
            .map(|label| (label.case_digest.as_str(), label.label.as_str()))
            .collect();
        if labels.len() != manifest.cases.len() {
            return Err(GoalError::Invalid(format!(
                "evidence for position {} does not cover every case",
                step.position
            )));
        }
        let mut accepted = BTreeMap::new();
        let mut answer_map = BTreeMap::new();
        for case in &manifest.cases {
            let label = labels.get(case.input_sha256.as_str()).ok_or_else(|| {
                GoalError::Invalid(format!(
                    "evidence for position {} is missing case {}",
                    step.position, case.case_id
                ))
            })?;
            accepted.insert(case.case_id.clone(), *label == "accepted");
        }
        for answer in &answers.answers {
            if let Some(text) = &answer.answer {
                answer_map.insert(answer.case_id.clone(), text.clone());
            }
        }
        let data = ReceiptData {
            receipt: usage,
            accepted,
            answers: answer_map,
        };
        let slot = match step.arm {
            Arm::Baseline => &mut baseline,
            Arm::Utility => &mut utility,
        };
        if slot.insert(step.repeat, data).is_some() {
            return Err(GoalError::Invalid(format!(
                "duplicate receipt for {} repeat {}",
                step.arm.as_str(),
                step.repeat
            )));
        }
    }
    if baseline.len() != input.plan.repeats || utility.len() != input.plan.repeats {
        return Err(GoalError::Invalid(
            "missing receipt for one arm or repeat".into(),
        ));
    }
    let refs: Vec<&str> = session_list.iter().map(String::as_str).collect();
    check_unique_sessions(&refs)?;
    Ok((baseline, utility))
}

/// Every archived response must come from its own nonempty responder session.
pub(crate) fn check_unique_sessions(sessions: &[&str]) -> Result<(), GoalError> {
    let mut seen = BTreeSet::new();
    for session in sessions {
        if session.trim().is_empty() {
            return Err(GoalError::Invalid(
                "an archived receipt has an empty responder session".into(),
            ));
        }
        if !seen.insert(*session) {
            return Err(GoalError::Invalid(format!(
                "responder session {session} appears in more than one receipt"
            )));
        }
    }
    Ok(())
}

pub(crate) fn validate_receipt(
    plan: &RepeatPlan,
    step: &PlanStep,
    usage: &UsageReceipt,
    dir: &Path,
) -> Result<(), GoalError> {
    if usage.schema != RECEIPT_SCHEMA
        || usage.position != step.position
        || usage.repeat != step.repeat
        || usage.arm != step.arm
        || usage.run_id != step.run_id
        || usage.session.trim().is_empty()
    {
        return Err(GoalError::Invalid(format!(
            "receipt for position {} does not bind its plan step",
            step.position
        )));
    }
    if usage.refused {
        return Err(GoalError::Invalid(format!(
            "receipt for position {} is a retained refusal: {}",
            step.position,
            usage.refusal.clone().unwrap_or_default()
        )));
    }
    if usage.prompt_sha256 != step.tasksheet_sha256 || usage.prompt_bytes != step.tasksheet_bytes {
        return Err(GoalError::Invalid(format!(
            "receipt for position {} does not bind the frozen prompt",
            step.position
        )));
    }
    if usage.assistant_messages != 1 || usage.tool_steps != 0 || usage.finish != "stop" {
        return Err(GoalError::Invalid(format!(
            "receipt for position {} violates the tool-free single-message contract",
            step.position
        )));
    }
    let (provider, model) = plan
        .responder_model
        .split_once('/')
        .ok_or_else(|| GoalError::Invalid("plan responder model is not provider/model".into()))?;
    if usage.provider != provider
        || usage.model != model
        || usage.variant.as_deref() != Some(plan.responder_variant.as_str())
        || usage.agent != plan.agent
    {
        return Err(GoalError::Invalid(format!(
            "receipt for position {} used a different responder configuration",
            step.position
        )));
    }
    if usage.tokens.input == 0 || usage.tokens.output == 0 {
        return Err(GoalError::Invalid(format!(
            "receipt for position {} has missing token telemetry",
            step.position
        )));
    }
    if !usage.cost_usd_reported.is_finite() || usage.cost_usd_reported <= 0.0 {
        return Err(GoalError::Invalid(format!(
            "receipt for position {} has no positive cost telemetry",
            step.position
        )));
    }
    if usage.cost_usd_reported > plan.max_cost_usd
        || usage.wall_ms > plan.max_wall_secs.saturating_mul(1000)
        || usage.tokens.output > plan.output_token_ceiling
        || usage.output_bytes > plan.answer_byte_ceiling
    {
        return Err(GoalError::Invalid(format!(
            "receipt for position {} exceeds a declared ceiling",
            step.position
        )));
    }
    let raw = std::fs::read(dir.join("raw.jsonl"))?;
    if sha256_hex(&raw) != usage.raw_sha256 {
        return Err(GoalError::Invalid(format!(
            "raw stream for position {} does not match its receipt",
            step.position
        )));
    }
    let stream = parse_run_stream(&String::from_utf8_lossy(&raw));
    if !stream.errors.is_empty() || stream.tool_events > 0 {
        return Err(GoalError::Invalid(format!(
            "raw stream for position {} shows a tool or error event",
            step.position
        )));
    }
    if stream.sessions.len() != 1 || stream.completions != 1 {
        return Err(GoalError::Invalid(format!(
            "raw stream for position {} has {} sessions and {} completion events",
            step.position,
            stream.sessions.len(),
            stream.completions
        )));
    }
    let answers_bytes = std::fs::read(dir.join("answers.json"))?;
    if answers_bytes.as_slice() != stream.text.as_bytes()
        || answers_bytes.len() as u64 != usage.output_bytes
        || sha256_hex(&answers_bytes) != usage.output_sha256
    {
        return Err(GoalError::Invalid(format!(
            "answers file for position {} is not the text parsed from its raw stream",
            step.position
        )));
    }
    if stream.session.as_deref() != Some(usage.session.as_str())
        || stream.finish.as_deref() != Some(usage.finish.as_str())
        || stream.tokens != Some(usage.tokens)
        || stream
            .cost
            .is_none_or(|cost| (cost - usage.cost_usd_reported).abs() > 1e-9)
    {
        return Err(GoalError::Invalid(format!(
            "raw stream telemetry for position {} disagrees with its receipt",
            step.position
        )));
    }
    Ok(())
}

/// Preregistered completeness: one nonempty answer per case, no extra case.
pub(crate) fn check_answer_set(
    answers: &ReplayAnswers,
    expected: &[String],
) -> Result<(), GoalError> {
    if answers.answers.len() != expected.len() {
        return Err(GoalError::Invalid(format!(
            "answer set has {} entries for {} cases",
            answers.answers.len(),
            expected.len()
        )));
    }
    let mut seen = BTreeSet::new();
    for answer in &answers.answers {
        if answer
            .answer
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
        {
            return Err(GoalError::Invalid(format!(
                "case {} has a missing or null answer",
                answer.case_id
            )));
        }
        if !seen.insert(answer.case_id.as_str()) {
            return Err(GoalError::Invalid(format!(
                "duplicate answer for case {}",
                answer.case_id
            )));
        }
    }
    for case_id in expected {
        if !seen.contains(case_id.as_str()) {
            return Err(GoalError::Invalid(format!(
                "answer set is missing case {case_id}"
            )));
        }
    }
    Ok(())
}

fn verify_answers(
    reference: &[u8],
    answers_bytes: &[u8],
    step: &PlanStep,
    usage: &UsageReceipt,
    manifest: &PacketManifest,
) -> Result<crate::evidence::Evidence, GoalError> {
    let candidate = crate::replay::CandidateIdentity {
        name: match step.arm {
            Arm::Baseline => "relevance-only".into(),
            Arm::Utility => "outcome-weighted".into(),
        },
        version: "1".into(),
    };
    let cost_micro_usd = (usage.cost_usd_reported * 1_000_000.0).round() as u64;
    let context = context_for(reference, &step.run_id, candidate, None, cost_micro_usd)?;
    let context_bytes = serde_json::to_vec(&context).map_err(GoalError::from)?;
    crate::replay::verify_replay(reference, answers_bytes, &context_bytes)
        .map(|verification| verification.evidence)
        .map_err(|error| {
            GoalError::Invalid(format!(
                "position {} answers failed exact verification: {error}",
                step.position
            ))
        })
        .and_then(|evidence| {
            if evidence.labels.len() != manifest.cases.len() {
                Err(GoalError::Invalid(
                    "verified evidence does not cover every case".into(),
                ))
            } else {
                Ok(evidence)
            }
        })
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, GoalError> {
    let bytes = std::fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(GoalError::from)
}
