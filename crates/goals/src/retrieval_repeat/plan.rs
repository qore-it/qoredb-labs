use std::path::Path;

use crate::GoalError;
use crate::canonical::{digest_of, sha256_hex};
use crate::retrieval_pilot::{Arm, PacketManifest, Tasksheet, audit_pair};

use super::{PLAN_SCHEMA, PlanStep, RepeatPlan};

pub struct PlanInput<'a> {
    pub baseline_manifest: &'a PacketManifest,
    pub utility_manifest: &'a PacketManifest,
    pub baseline_tasksheet_path: &'a Path,
    pub utility_tasksheet_path: &'a Path,
    pub baseline_tasksheet_bytes: &'a [u8],
    pub utility_tasksheet_bytes: &'a [u8],
    pub order: &'a [String],
    pub responder_model: &'a str,
    pub responder_variant: &'a str,
    pub agent: &'a str,
    pub max_wall_secs: u64,
    pub max_cost_usd: f64,
    pub max_study_usd: f64,
    pub output_token_ceiling: u64,
    pub answer_byte_ceiling: u64,
}

pub fn build_plan(input: &PlanInput<'_>) -> Result<RepeatPlan, GoalError> {
    let baseline = parse_tasksheet(input.baseline_tasksheet_bytes, "baseline")?;
    let utility = parse_tasksheet(input.utility_tasksheet_bytes, "utility")?;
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
    if baseline.run_id != utility.run_id {
        return Err(GoalError::Invalid(
            "both arms must use the same neutral run_id".into(),
        ));
    }
    if baseline.instructions != utility.instructions {
        return Err(GoalError::Invalid(
            "both arms must use the same instruction text".into(),
        ));
    }
    if baseline.cases.len() != utility.cases.len()
        || baseline
            .cases
            .iter()
            .zip(&utility.cases)
            .any(|(left, right)| left.case_id != right.case_id)
    {
        return Err(GoalError::Invalid(
            "both arms must carry the same ordered case IDs".into(),
        ));
    }
    check_tasksheet_matches_manifest(&baseline, input.baseline_manifest)?;
    check_tasksheet_matches_manifest(&utility, input.utility_manifest)?;
    validate_order(input.order)?;
    if input.responder_model.split('/').count() < 2 || input.responder_model.trim().is_empty() {
        return Err(GoalError::Invalid(
            "--model must be provider/model (optionally with a variant flag)".into(),
        ));
    }
    if input.responder_variant.trim().is_empty() {
        return Err(GoalError::Invalid("--variant must not be empty".into()));
    }
    if input.agent.trim().is_empty() {
        return Err(GoalError::Invalid("--agent must not be empty".into()));
    }
    if !input.max_cost_usd.is_finite() || input.max_cost_usd <= 0.0 {
        return Err(GoalError::Invalid(
            "--max-cost-usd must be finite and positive".into(),
        ));
    }
    if !input.max_study_usd.is_finite() || input.max_study_usd < input.max_cost_usd {
        return Err(GoalError::Invalid(
            "--max-study-usd must be finite and at least the per-call ceiling".into(),
        ));
    }
    if input.max_wall_secs == 0 || input.output_token_ceiling == 0 || input.answer_byte_ceiling == 0
    {
        return Err(GoalError::Invalid(
            "wall, output-token and answer-byte ceilings must be positive".into(),
        ));
    }
    let baseline_sha = sha256_hex(input.baseline_tasksheet_bytes);
    let utility_sha = sha256_hex(input.utility_tasksheet_bytes);
    let mut steps = Vec::new();
    let mut position = 1;
    for (index, pair) in input.order.iter().enumerate() {
        let repeat = index + 1;
        for token in pair.chars() {
            let arm = match token {
                'A' => Arm::Baseline,
                'B' => Arm::Utility,
                _ => {
                    return Err(GoalError::Invalid(format!(
                        "order entry {pair} must contain only A and B"
                    )));
                }
            };
            let (path, sha, bytes) = match arm {
                Arm::Baseline => (
                    input.baseline_tasksheet_path,
                    baseline_sha.clone(),
                    input.baseline_tasksheet_bytes.len() as u64,
                ),
                Arm::Utility => (
                    input.utility_tasksheet_path,
                    utility_sha.clone(),
                    input.utility_tasksheet_bytes.len() as u64,
                ),
            };
            steps.push(PlanStep {
                position,
                repeat,
                arm,
                run_id: baseline.run_id.clone(),
                tasksheet_path: path.display().to_string(),
                tasksheet_sha256: sha,
                tasksheet_bytes: bytes,
            });
            position += 1;
        }
    }
    let plan = RepeatPlan {
        schema: PLAN_SCHEMA.into(),
        task: input.baseline_manifest.task.clone(),
        repeats: input.order.len(),
        order: input.order.to_vec(),
        responder_model: input.responder_model.to_string(),
        responder_variant: input.responder_variant.to_string(),
        agent: input.agent.to_string(),
        baseline_tasksheet_sha256: baseline_sha,
        utility_tasksheet_sha256: utility_sha,
        baseline_manifest_digest: digest_of(input.baseline_manifest).map_err(GoalError::from)?,
        utility_manifest_digest: digest_of(input.utility_manifest).map_err(GoalError::from)?,
        max_wall_secs: input.max_wall_secs,
        max_cost_usd: input.max_cost_usd,
        max_study_usd: input.max_study_usd,
        output_token_ceiling: input.output_token_ceiling,
        answer_byte_ceiling: input.answer_byte_ceiling,
        steps,
    };
    validate_plan(&plan)?;
    Ok(plan)
}

fn parse_tasksheet(bytes: &[u8], label: &str) -> Result<Tasksheet, GoalError> {
    serde_json::from_slice(bytes)
        .map_err(|error| GoalError::Invalid(format!("{label} task sheet: {error}")))
}

fn check_tasksheet_matches_manifest(
    tasksheet: &Tasksheet,
    manifest: &PacketManifest,
) -> Result<(), GoalError> {
    if tasksheet.cases.len() != manifest.cases.len() {
        return Err(GoalError::Invalid(
            "task sheet case count does not match its manifest".into(),
        ));
    }
    for (task, case) in tasksheet.cases.iter().zip(&manifest.cases) {
        if task.case_id != case.case_id || sha256_hex(task.input.as_bytes()) != case.input_sha256 {
            return Err(GoalError::Invalid(format!(
                "task sheet input for {} does not match its manifest",
                task.case_id
            )));
        }
        if task.input.len() != case.input_bytes {
            return Err(GoalError::Invalid(format!(
                "task sheet byte length for {} does not match its manifest",
                task.case_id
            )));
        }
    }
    Ok(())
}

/// Strict execution/scoring contract for a loaded plan vector.
pub fn validate_plan(plan: &RepeatPlan) -> Result<(), GoalError> {
    if plan.schema != PLAN_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "plan schema must be {PLAN_SCHEMA}"
        )));
    }
    plan.task.validate()?;
    validate_order(&plan.order)?;
    if plan.repeats != plan.order.len() {
        return Err(GoalError::Invalid(
            "plan repeat count does not match its declared order".into(),
        ));
    }
    if plan.steps.len() != 2 * plan.repeats {
        return Err(GoalError::Invalid(format!(
            "plan has {} steps for {} repeats",
            plan.steps.len(),
            plan.repeats
        )));
    }
    if plan.responder_model.split_once('/').is_none()
        || plan.responder_variant.trim().is_empty()
        || plan.agent.trim().is_empty()
    {
        return Err(GoalError::Invalid(
            "plan responder identity is incomplete".into(),
        ));
    }
    if !plan.max_cost_usd.is_finite()
        || plan.max_cost_usd <= 0.0
        || !plan.max_study_usd.is_finite()
        || plan.max_study_usd < plan.max_cost_usd
        || plan.max_wall_secs == 0
        || plan.output_token_ceiling == 0
        || plan.answer_byte_ceiling == 0
    {
        return Err(GoalError::Invalid(
            "plan ceilings are not a valid bounded budget".into(),
        ));
    }
    if !is_sha256(&plan.baseline_tasksheet_sha256) || !is_sha256(&plan.utility_tasksheet_sha256) {
        return Err(GoalError::Invalid(
            "plan arm task-sheet hashes are not canonical SHA-256 strings".into(),
        ));
    }
    let mut run_id: Option<&str> = None;
    let mut bytes: Option<u64> = None;
    for (index, step) in plan.steps.iter().enumerate() {
        let position = index + 1;
        let repeat = index / 2 + 1;
        let pair = plan.order.get(repeat - 1).ok_or_else(|| {
            GoalError::Invalid(format!("position {position} has no declared order pair"))
        })?;
        let arm = match pair.as_bytes().get(index % 2) {
            Some(b'A') => Arm::Baseline,
            Some(b'B') => Arm::Utility,
            _ => {
                return Err(GoalError::Invalid(format!(
                    "position {position} does not map to an arm"
                )));
            }
        };
        if step.position != position {
            return Err(GoalError::Invalid(format!(
                "plan position {} is not the contiguous index {position}",
                step.position
            )));
        }
        if step.repeat != repeat {
            return Err(GoalError::Invalid(format!(
                "plan position {position} declares repeat {} but must be {repeat}",
                step.repeat
            )));
        }
        if step.arm != arm {
            return Err(GoalError::Invalid(format!(
                "plan position {position} arms {} outside the declared order",
                step.arm.as_str()
            )));
        }
        if step.run_id.trim().is_empty() {
            return Err(GoalError::Invalid(format!(
                "plan position {position} has an empty run id"
            )));
        }
        match run_id {
            Some(expected) if expected != step.run_id => {
                return Err(GoalError::Invalid(
                    "plan steps do not share one neutral run id".into(),
                ));
            }
            Some(_) => {}
            None => run_id = Some(step.run_id.as_str()),
        }
        if step.tasksheet_bytes == 0 {
            return Err(GoalError::Invalid(format!(
                "plan position {position} has an empty prompt"
            )));
        }
        match bytes {
            Some(expected) if expected != step.tasksheet_bytes => {
                return Err(GoalError::Invalid(
                    "plan steps do not share one byte budget".into(),
                ));
            }
            Some(_) => {}
            None => bytes = Some(step.tasksheet_bytes),
        }
        if !is_sha256(&step.tasksheet_sha256) {
            return Err(GoalError::Invalid(format!(
                "plan position {position} has a non-canonical prompt hash"
            )));
        }
        let canonical = match step.arm {
            Arm::Baseline => &plan.baseline_tasksheet_sha256,
            Arm::Utility => &plan.utility_tasksheet_sha256,
        };
        if &step.tasksheet_sha256 != canonical {
            return Err(GoalError::Invalid(format!(
                "plan position {position} does not bind its arm's canonical prompt hash"
            )));
        }
    }
    Ok(())
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The declared design is four paired repeats launched AB, BA, AB, BA.
pub fn validate_order(order: &[String]) -> Result<(), GoalError> {
    if order.len() != 4 {
        return Err(GoalError::Invalid(
            "the predeclared design requires exactly four paired repeats".into(),
        ));
    }
    for (index, pair) in order.iter().enumerate() {
        let expected = if index % 2 == 0 { "AB" } else { "BA" };
        if pair != expected {
            return Err(GoalError::Invalid(format!(
                "order entry {} must be {expected}, got {pair}",
                index + 1
            )));
        }
    }
    Ok(())
}
