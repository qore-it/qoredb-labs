use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use serde_json::Value;

use crate::GoalError;
use crate::canonical::sha256_hex;
use crate::reasoning::types::{Phase, ReasoningReceipt};
use crate::retrieval_repeat::TokenUsage;
use crate::retrieval_repeat::run::parse_run_stream;

use super::types::AnswerEnvelope;

pub const RECEIPT_SCHEMA: &str = "qoredb-operational/receipt/v1";
pub const ANSWERS_SCHEMA: &str = "qoredb-operational/answers/v1";

pub struct RunOptions {
    pub tasksheet_path: PathBuf,
    pub out_dir: PathBuf,
    pub run_id: String,
    pub stage: String,
    pub workspace: PathBuf,
    pub config: PathBuf,
    pub opencode: String,
    pub model: String,
    pub variant: String,
    pub agent: String,
    pub max_wall_secs: u64,
    pub max_cost_usd: f64,
    pub cap_tokens: u64,
    pub answer_byte_ceiling: u64,
}

pub fn run(options: &RunOptions) -> Result<ReasoningReceipt, GoalError> {
    run_with_schema(options, ANSWERS_SCHEMA, RECEIPT_SCHEMA)
}

pub fn run_with_schema(
    options: &RunOptions,
    answer_schema: &str,
    receipt_schema: &str,
) -> Result<ReasoningReceipt, GoalError> {
    verify_declared_cap(&options.config, &options.model, options.cap_tokens)?;
    let tasksheet = std::fs::read(&options.tasksheet_path).map_err(|error| {
        GoalError::Invalid(format!("{}: {error}", options.tasksheet_path.display()))
    })?;
    if let Some(parent) = options.out_dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir(&options.out_dir).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            GoalError::Invalid(format!(
                "output directory {} already exists; refusing to overwrite",
                options.out_dir.display()
            ))
        } else {
            GoalError::from(error)
        }
    })?;
    let model_flag = format!("{}#{}", options.model, options.variant);
    let title = format!("r7-{}", options.stage);
    let mut command = Command::new("timeout");
    command
        .arg("-k")
        .arg("5")
        .arg("-s")
        .arg("KILL")
        .arg(options.max_wall_secs.to_string())
        .arg(&options.opencode)
        .args([
            "run",
            "--agent",
            &options.agent,
            "--format",
            "json",
            "--model",
            &model_flag,
            "--title",
            &title,
            "--archived",
        ])
        .current_dir(&options.workspace)
        .env("PWD", &options.workspace)
        .env("OPENCODE_CONFIG", &options.config)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = command
        .spawn()
        .map_err(|error| GoalError::Invalid(format!("could not start responder: {error}")))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| GoalError::Invalid("responder stdin unavailable".into()))?;
    let payload = tasksheet.clone();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&payload);
        let _ = stdin.flush();
    });
    let output = child.wait_with_output().map_err(GoalError::from)?;
    let _ = writer.join();
    let wall_ms = started.elapsed().as_millis() as u64;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    std::fs::write(options.out_dir.join("raw.jsonl"), output.stdout.as_slice())?;
    std::fs::write(options.out_dir.join("stderr.txt"), stderr.as_bytes())?;
    let stream = parse_run_stream(&stdout);
    std::fs::write(options.out_dir.join("answers.json"), stream.text.as_bytes())?;
    let mut refusals = Vec::new();
    if !output.status.success() {
        refusals.push(format!("responder exited with {}", output.status));
    }
    if wall_ms > options.max_wall_secs.saturating_mul(1000) {
        refusals.push("wall over ceiling".into());
    }
    if stream.tool_events > 0 {
        refusals.push(format!("{} tool events", stream.tool_events));
    }
    if !stream.errors.is_empty() {
        refusals.push(format!("responder error: {}", stream.errors.join("; ")));
    }
    if stream.completions != 1 || stream.sessions.len() != 1 {
        refusals.push(format!(
            "{} sessions and {} completions",
            stream.sessions.len(),
            stream.completions
        ));
    }
    let session = stream.session.clone().unwrap_or_default();
    if session.is_empty() {
        refusals.push("no session id".into());
    }
    let mut message = None;
    if !session.is_empty() {
        match fetch_message(
            &options.opencode,
            &options.workspace,
            &options.config,
            &session,
        ) {
            Ok(info) => {
                if info.assistant_messages != 1 {
                    refusals.push(format!("{} assistant messages", info.assistant_messages));
                }
                if info.tool_steps > 0 {
                    refusals.push(format!("{} tool content blocks", info.tool_steps));
                }
                if info.finish.as_deref() != Some("stop") {
                    refusals.push(format!("finish {:?}", info.finish));
                }
                if let Some(error) = &info.error {
                    refusals.push(format!("assistant error {error}"));
                }
                message = Some(info);
            }
            Err(error) => refusals.push(format!("session receipt unavailable: {error}")),
        }
    }
    let (provider, model, variant, agent, tokens, cost) = match &message {
        Some(info) => (
            info.provider.clone(),
            info.model.clone(),
            info.variant.clone(),
            info.agent.clone(),
            info.tokens,
            info.cost,
        ),
        None => (
            String::new(),
            options.model.clone(),
            Some(options.variant.clone()),
            options.agent.clone(),
            stream.tokens.unwrap_or_default(),
            stream.cost.unwrap_or(0.0),
        ),
    };
    if tokens.input == 0 || tokens.output == 0 {
        refusals.push("missing token telemetry".into());
    }
    if !cost.is_finite() || cost <= 0.0 {
        refusals.push("missing positive cost telemetry".into());
    }
    if cost > options.max_cost_usd {
        refusals.push("cost over ceiling".into());
    }
    if stream.text.len() as u64 > options.answer_byte_ceiling {
        refusals.push("answer over byte ceiling".into());
    }
    if let Err(error) = validate_answer(&stream.text, &options.run_id, answer_schema) {
        refusals.push(error.to_string());
    }
    let receipt = ReasoningReceipt {
        schema: receipt_schema.into(),
        stage: options.stage.clone(),
        phase: Phase::Single,
        run_id: options.run_id.clone(),
        session,
        agent,
        provider,
        model,
        variant,
        assistant_messages: message.as_ref().map_or(0, |info| info.assistant_messages),
        tool_steps: stream.tool_events + message.as_ref().map_or(0, |info| info.tool_steps),
        prompt_sha256: sha256_hex(&tasksheet),
        prompt_bytes: tasksheet.len() as u64,
        answer_sha256: sha256_hex(stream.text.as_bytes()),
        answer_bytes: stream.text.len() as u64,
        finish: message
            .as_ref()
            .and_then(|info| info.finish.clone())
            .or(stream.finish.clone())
            .unwrap_or_default(),
        tokens,
        cost_usd_reported: cost,
        wall_ms,
        declared_output_cap: options.cap_tokens,
        config_sha256: sha256_hex(&std::fs::read(&options.config)?),
        refused: !refusals.is_empty(),
        refusal: if refusals.is_empty() {
            None
        } else {
            Some(refusals.join("; "))
        },
        raw_sha256: sha256_hex(output.stdout.as_slice()),
    };
    if let Some(reason) = &receipt.refusal {
        std::fs::write(options.out_dir.join("refusal.txt"), reason.as_bytes())?;
    }
    std::fs::write(
        options.out_dir.join("usage.json"),
        serde_json::to_vec_pretty(&receipt).map_err(GoalError::from)?,
    )?;
    Ok(receipt)
}

fn validate_answer(text: &str, run_id: &str, schema: &str) -> Result<(), GoalError> {
    let envelope: AnswerEnvelope = serde_json::from_str(text)
        .map_err(|error| GoalError::Invalid(format!("answer JSON: {error}")))?;
    if envelope.schema != schema {
        return Err(GoalError::Invalid("answer schema mismatch".into()));
    }
    if envelope.run_id != run_id {
        return Err(GoalError::Invalid("answer run_id mismatch".into()));
    }
    if envelope.answers.is_empty() {
        return Err(GoalError::Invalid("answer list is empty".into()));
    }
    Ok(())
}

pub fn validate_archived(
    receipt: &ReasoningReceipt,
    raw: &[u8],
    answers: &[u8],
) -> Result<(), GoalError> {
    validate_archived_with_schema(receipt, raw, answers, ANSWERS_SCHEMA, RECEIPT_SCHEMA)
}

pub fn validate_archived_with_schema(
    receipt: &ReasoningReceipt,
    raw: &[u8],
    answers: &[u8],
    answer_schema: &str,
    receipt_schema: &str,
) -> Result<(), GoalError> {
    if receipt.schema != receipt_schema
        || receipt.refused
        || receipt.finish != "stop"
        || receipt.assistant_messages != 1
        || receipt.tool_steps != 0
        || receipt.session.trim().is_empty()
        || !receipt.cost_usd_reported.is_finite()
        || receipt.cost_usd_reported <= 0.0
        || receipt.tokens.input == 0
        || receipt.tokens.output == 0
        || receipt.declared_output_cap == 0
        || receipt.tokens.output + receipt.tokens.reasoning > receipt.declared_output_cap
        || receipt.config_sha256.len() != 64
    {
        return Err(GoalError::Invalid(
            "inadmissible operational receipt".into(),
        ));
    }
    let stream = parse_run_stream(&String::from_utf8_lossy(raw));
    if sha256_hex(raw) != receipt.raw_sha256
        || sha256_hex(answers) != receipt.answer_sha256
        || answers.len() as u64 != receipt.answer_bytes
        || stream.text.as_bytes() != answers
        || stream.tokens != Some(receipt.tokens)
        || stream.session.as_deref() != Some(receipt.session.as_str())
        || stream.sessions.len() != 1
        || stream.completions != 1
        || stream.tool_events != 0
        || !stream.errors.is_empty()
        || stream
            .cost
            .is_none_or(|cost| (cost - receipt.cost_usd_reported).abs() > 1e-9)
    {
        return Err(GoalError::Invalid(
            "archived operational response does not match its raw stream".into(),
        ));
    }
    validate_answer(&stream.text, &receipt.run_id, answer_schema)
}

fn verify_declared_cap(config: &Path, model: &str, cap: u64) -> Result<(), GoalError> {
    let value: Value = serde_json::from_slice(&std::fs::read(config)?)
        .map_err(|error| GoalError::Invalid(format!("config: {error}")))?;
    let (provider, model_id) = model
        .split_once('/')
        .ok_or_else(|| GoalError::Invalid("model must be provider/model".into()))?;
    let declared = value
        .get("providers")
        .and_then(|providers| providers.get(provider))
        .and_then(|provider| provider.get("models"))
        .and_then(|models| models.get(model_id))
        .and_then(|model| model.get("limit"))
        .and_then(|limit| limit.get("output"))
        .and_then(Value::as_u64);
    if declared != Some(cap) {
        return Err(GoalError::Invalid(format!(
            "config does not declare limit.output={cap} for {model}"
        )));
    }
    Ok(())
}

struct MessageInfo {
    agent: String,
    provider: String,
    model: String,
    variant: Option<String>,
    assistant_messages: u64,
    tool_steps: u64,
    finish: Option<String>,
    error: Option<String>,
    tokens: TokenUsage,
    cost: f64,
}

fn fetch_message(
    opencode: &str,
    workspace: &Path,
    config: &Path,
    session: &str,
) -> Result<MessageInfo, GoalError> {
    let path = format!("/api/session/{session}/message?type=assistant&limit=8");
    let output = Command::new("timeout")
        .args(["-k", "5", "-s", "KILL", "30"])
        .arg(opencode)
        .args(["api", "get", &path])
        .current_dir(workspace)
        .env("PWD", workspace)
        .env("OPENCODE_CONFIG", config)
        .output()
        .map_err(GoalError::from)?;
    if !output.status.success() {
        return Err(GoalError::Invalid("message API call failed".into()));
    }
    let page: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| GoalError::Invalid(format!("message page: {error}")))?;
    let data = page
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| GoalError::Invalid("message page has no data".into()))?;
    let message = data
        .first()
        .ok_or_else(|| GoalError::Invalid("no assistant message".into()))?;
    let model = message.get("model").cloned().unwrap_or(Value::Null);
    let content = message
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let tool_steps = content
        .iter()
        .filter(|block| {
            !matches!(
                block.get("type").and_then(Value::as_str),
                Some("text" | "reasoning")
            )
        })
        .count() as u64;
    Ok(MessageInfo {
        agent: message
            .get("agent")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        provider: model
            .get("providerID")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        model: model
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        variant: model
            .get("variant")
            .and_then(Value::as_str)
            .map(str::to_string),
        assistant_messages: data.len() as u64,
        tool_steps,
        finish: message
            .get("finish")
            .and_then(Value::as_str)
            .map(str::to_string),
        error: message
            .get("error")
            .filter(|error| !error.is_null())
            .map(|error| error.to_string()),
        tokens: message.get("tokens").map(parse_tokens).unwrap_or_default(),
        cost: message.get("cost").and_then(Value::as_f64).unwrap_or(0.0),
    })
}

fn parse_tokens(value: &Value) -> TokenUsage {
    TokenUsage {
        input: value.get("input").and_then(Value::as_u64).unwrap_or(0),
        output: value.get("output").and_then(Value::as_u64).unwrap_or(0),
        reasoning: value.get("reasoning").and_then(Value::as_u64).unwrap_or(0),
        cache_read: value
            .get("cache")
            .and_then(|cache| cache.get("read"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        cache_write: value
            .get("cache")
            .and_then(|cache| cache.get("write"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
    }
}
