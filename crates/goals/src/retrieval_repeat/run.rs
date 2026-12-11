use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::GoalError;
use crate::canonical::sha256_hex;

use super::plan::validate_plan;
use super::{PlanStep, RECEIPT_SCHEMA, RepeatPlan, UsageReceipt};

pub struct RunOptions {
    pub plan_path: PathBuf,
    pub lab: PathBuf,
    pub workspace: PathBuf,
    pub config: PathBuf,
    pub opencode: String,
    pub resume: bool,
}

#[derive(Debug, Default)]
pub struct RunSummary {
    pub launched: usize,
    pub skipped: usize,
    pub refused: usize,
    pub spent_usd: f64,
}

pub fn run_plan(options: &RunOptions) -> Result<RunSummary, GoalError> {
    let plan = read_plan(&options.plan_path)?;
    std::fs::create_dir_all(options.lab.join("receipts"))?;
    let mut summary = RunSummary::default();
    let mut spent = 0.0f64;
    for step in &plan.steps {
        let dir = receipt_dir(&options.lab, step);
        let usage_path = dir.join("usage.json");
        let tasksheet = std::fs::read(&step.tasksheet_path)
            .map_err(|error| GoalError::Invalid(format!("{}: {error}", step.tasksheet_path)))?;
        if tasksheet.len() as u64 != step.tasksheet_bytes
            || sha256_hex(&tasksheet) != step.tasksheet_sha256
        {
            return Err(GoalError::Invalid(format!(
                "task sheet for position {} changed after planning",
                step.position
            )));
        }
        match std::fs::create_dir(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                if usage_path.exists() {
                    if !options.resume {
                        return Err(GoalError::Invalid(format!(
                            "receipt already exists at {}; pass --resume to continue a partial plan",
                            dir.display()
                        )));
                    }
                    let receipt: UsageReceipt = read_json(&usage_path)?;
                    validate_archived_receipt(step, &receipt)?;
                    summary.skipped += 1;
                    if receipt.refused {
                        summary.refused += 1;
                    }
                    spent += receipt.cost_usd_reported;
                    continue;
                }
                return Err(GoalError::Invalid(format!(
                    "step directory {} is reserved but has no receipt; refusing to re-run an ambiguous partial launch",
                    dir.display()
                )));
            }
            Err(error) => return Err(error.into()),
        }
        let receipt = step::execute_step(
            step,
            &plan,
            &dir,
            &options.workspace,
            &options.config,
            &options.opencode,
            &tasksheet,
        )?;
        spent += receipt.cost_usd_reported;
        if spent > plan.max_study_usd {
            write_json(&usage_path, &receipt)?;
            return Err(GoalError::Invalid(format!(
                "study spend ${spent:.6} exceeds ceiling ${:.6}",
                plan.max_study_usd
            )));
        }
        write_json(&usage_path, &receipt)?;
        summary.launched += 1;
        if receipt.refused {
            summary.refused += 1;
        }
    }
    summary.spent_usd = spent;
    Ok(summary)
}

pub struct SingleOptions {
    pub tasksheet_path: PathBuf,
    pub out_dir: PathBuf,
    pub run_id: String,
    pub arm: crate::retrieval_pilot::Arm,
    pub workspace: PathBuf,
    pub config: PathBuf,
    pub opencode: String,
    pub responder_model: String,
    pub responder_variant: String,
    pub agent: String,
    pub max_wall_secs: u64,
    pub max_cost_usd: f64,
    pub max_study_usd: f64,
    pub output_token_ceiling: u64,
    pub answer_byte_ceiling: u64,
}

/// Run one frozen task sheet, for example the training calibration pass.
pub fn run_single(options: &SingleOptions) -> Result<UsageReceipt, GoalError> {
    let tasksheet = std::fs::read(&options.tasksheet_path).map_err(|error| {
        GoalError::Invalid(format!("{}: {error}", options.tasksheet_path.display()))
    })?;
    if let Some(parent) = options.out_dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir(&options.out_dir).map_err(|error| {
        if error.kind() == ErrorKind::AlreadyExists {
            GoalError::Invalid(format!(
                "output directory {} already exists; refusing to overwrite an archived run-one output",
                options.out_dir.display()
            ))
        } else {
            GoalError::from(error)
        }
    })?;
    let plan = RepeatPlan {
        schema: super::PLAN_SCHEMA.into(),
        task: crate::model::TaskKey::new("research.retrieval-f2", "relevance-vs-outcome"),
        repeats: 1,
        order: vec!["A".into()],
        responder_model: options.responder_model.clone(),
        responder_variant: options.responder_variant.clone(),
        agent: options.agent.clone(),
        baseline_tasksheet_sha256: sha256_hex(&tasksheet),
        utility_tasksheet_sha256: sha256_hex(&tasksheet),
        baseline_manifest_digest: "single".into(),
        utility_manifest_digest: "single".into(),
        max_wall_secs: options.max_wall_secs,
        max_cost_usd: options.max_cost_usd,
        max_study_usd: options.max_study_usd,
        output_token_ceiling: options.output_token_ceiling,
        answer_byte_ceiling: options.answer_byte_ceiling,
        steps: Vec::new(),
    };
    let step = PlanStep {
        position: 1,
        repeat: 1,
        arm: options.arm,
        run_id: options.run_id.clone(),
        tasksheet_path: options.tasksheet_path.display().to_string(),
        tasksheet_sha256: sha256_hex(&tasksheet),
        tasksheet_bytes: tasksheet.len() as u64,
    };
    step::execute_step(
        &step,
        &plan,
        &options.out_dir,
        &options.workspace,
        &options.config,
        &options.opencode,
        &tasksheet,
    )
}

mod step;
pub use step::{StreamSummary, parse_run_stream};

pub fn receipt_dir(lab: &Path, step: &PlanStep) -> PathBuf {
    lab.join("receipts").join(format!(
        "pos{:02}-{}-r{}",
        step.position,
        step.arm.as_str(),
        step.repeat
    ))
}

fn read_plan(path: &Path) -> Result<RepeatPlan, GoalError> {
    let bytes = std::fs::read(path)?;
    let plan: RepeatPlan = serde_json::from_slice(&bytes).map_err(GoalError::from)?;
    validate_plan(&plan)?;
    Ok(plan)
}

fn validate_archived_receipt(step: &PlanStep, receipt: &UsageReceipt) -> Result<(), GoalError> {
    if receipt.schema != RECEIPT_SCHEMA
        || receipt.position != step.position
        || receipt.repeat != step.repeat
        || receipt.arm != step.arm
        || receipt.run_id != step.run_id
        || receipt.prompt_sha256 != step.tasksheet_sha256
        || receipt.prompt_bytes != step.tasksheet_bytes
    {
        return Err(GoalError::Invalid(format!(
            "archived receipt for position {} does not bind its plan step",
            step.position
        )));
    }
    Ok(())
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, GoalError> {
    let bytes = std::fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(GoalError::from)
}

fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), GoalError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}
