use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use serde_json::Value;

use crate::GoalError;
use crate::canonical::sha256_hex;
use crate::replay::ReplayAnswers;

use crate::retrieval_repeat::{PlanStep, RECEIPT_SCHEMA, RepeatPlan, TokenUsage, UsageReceipt};

#[allow(clippy::too_many_arguments)]
pub(super) fn execute_step(
    step: &PlanStep,
    plan: &RepeatPlan,
    dir: &Path,
    workspace: &Path,
    config: &Path,
    opencode: &str,
    tasksheet: &[u8],
) -> Result<UsageReceipt, GoalError> {
    let model_flag = format!("{}#{}", plan.responder_model, plan.responder_variant);
    let title = format!("f2-run-pos{:02}", step.position);
    let mut command = Command::new("timeout");
    command
        .arg("-k")
        .arg("5")
        .arg("-s")
        .arg("KILL")
        .arg(plan.max_wall_secs.to_string())
        .arg(opencode)
        .args([
            "run",
            "--agent",
            &plan.agent,
            "--format",
            "json",
            "--model",
            &model_flag,
            "--title",
            &title,
            "--archived",
        ])
        .current_dir(workspace)
        .env("PWD", workspace)
        .env("OPENCODE_CONFIG", config)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = command
        .spawn()
        .map_err(|error| GoalError::Invalid(format!("could not start responder CLI: {error}")))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| GoalError::Invalid("responder stdin unavailable".into()))?;
    let payload = tasksheet.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&payload);
        let _ = stdin.flush();
    });
    let output = child.wait_with_output().map_err(GoalError::from)?;
    let _ = writer.join();
    let wall_ms = started.elapsed().as_millis() as u64;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    std::fs::write(dir.join("raw.jsonl"), output.stdout.as_slice())?;
    std::fs::write(dir.join("stderr.txt"), stderr.as_bytes())?;
    std::fs::write(dir.join("answers.json"), stdout_text(&stdout).as_bytes())?;

    let stream = parse_run_stream(&stdout);
    let prompt_sha = sha256_hex(tasksheet);
    let text_bytes = stream.text.as_bytes();
    let output_sha = sha256_hex(text_bytes);

    let mut refusals: Vec<String> = Vec::new();
    if !output.status.success() {
        refusals.push(format!("responder exited with {}", output.status));
    }
    if wall_ms > plan.max_wall_secs.saturating_mul(1000) {
        refusals.push(format!("wall {wall_ms} ms over ceiling"));
    }
    if stream.tool_events > 0 {
        refusals.push(format!("{} tool events observed", stream.tool_events));
    }
    if !stream.errors.is_empty() {
        refusals.push(format!("responder error: {}", stream.errors.join("; ")));
    }
    if let Some(finish) = &stream.finish
        && finish != "stop"
    {
        refusals.push(format!("finish reason {finish}"));
    }
    let session = stream.session.clone().unwrap_or_default();
    if session.is_empty() {
        refusals.push("no session id in responder stream".into());
    }

    let mut message = None;
    if !session.is_empty() {
        match fetch_assistant_message(opencode, workspace, config, &session) {
            Ok(info) => {
                if info.assistant_messages != 1 {
                    refusals.push(format!(
                        "{} assistant messages in the session",
                        info.assistant_messages
                    ));
                }
                if info.tool_steps > 0 {
                    refusals.push(format!("{} tool content blocks", info.tool_steps));
                }
                if info.finish.as_deref() != Some("stop") {
                    refusals.push(format!("assistant finish {:?}", info.finish));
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
            plan.responder_model.clone(),
            Some(plan.responder_variant.clone()),
            plan.agent.clone(),
            stream.tokens.unwrap_or_default(),
            stream.cost.unwrap_or(0.0),
        ),
    };

    if tokens.input == 0 {
        refusals.push("no input token telemetry".into());
    }
    if tokens.output == 0 {
        refusals.push("no output token telemetry".into());
    }
    if !cost.is_finite() || cost <= 0.0 {
        refusals.push("no positive reported cost telemetry".into());
    }
    if cost > plan.max_cost_usd {
        refusals.push(format!("cost ${cost:.6} over per-call ceiling"));
    }
    if tokens.output > plan.output_token_ceiling {
        refusals.push(format!(
            "output {} tokens over ceiling {}",
            tokens.output, plan.output_token_ceiling
        ));
    }
    if text_bytes.len() as u64 > plan.answer_byte_ceiling {
        refusals.push(format!(
            "answer {} bytes over ceiling {}",
            text_bytes.len(),
            plan.answer_byte_ceiling
        ));
    }
    if let Some(expected) = &stream.cost
        && (expected - cost).abs() > 1e-9
    {
        refusals.push("stream and session cost disagree".into());
    }
    if let Err(error) = validate_answers_text(&stream.text, &step.run_id) {
        refusals.push(error.to_string());
    }

    let receipt = UsageReceipt {
        schema: RECEIPT_SCHEMA.into(),
        position: step.position,
        repeat: step.repeat,
        arm: step.arm,
        run_id: step.run_id.clone(),
        session,
        agent,
        provider,
        model,
        variant,
        assistant_messages: message.as_ref().map_or(0, |info| info.assistant_messages),
        tool_steps: stream.tool_events + message.as_ref().map_or(0, |info| info.tool_steps),
        prompt_sha256: prompt_sha,
        prompt_bytes: tasksheet.len() as u64,
        output_sha256: output_sha,
        output_bytes: text_bytes.len() as u64,
        finish: message
            .as_ref()
            .and_then(|info| info.finish.clone())
            .or(stream.finish.clone())
            .unwrap_or_default(),
        tokens,
        cost_usd_reported: cost,
        wall_ms,
        refused: !refusals.is_empty(),
        refusal: if refusals.is_empty() {
            None
        } else {
            Some(refusals.join("; "))
        },
        raw_sha256: sha256_hex(output.stdout.as_slice()),
    };
    if let Some(reason) = &receipt.refusal {
        std::fs::write(dir.join("refusal.txt"), reason.as_bytes())?;
    }
    Ok(receipt)
}
#[derive(Debug, Default)]
pub struct StreamSummary {
    pub session: Option<String>,
    pub sessions: std::collections::BTreeSet<String>,
    pub completions: u64,
    pub text: String,
    pub finish: Option<String>,
    pub cost: Option<f64>,
    pub tokens: Option<TokenUsage>,
    pub tool_events: u64,
    pub errors: Vec<String>,
}

pub fn parse_run_stream(stdout: &str) -> StreamSummary {
    let mut summary = StreamSummary::default();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            summary
                .errors
                .push("unparsable responder stream line".into());
            continue;
        };
        if let Some(session) = value.get("sessionID").and_then(Value::as_str) {
            summary.sessions.insert(session.to_string());
            if summary.session.is_none() {
                summary.session = Some(session.to_string());
            }
        }
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let part = value.get("part");
        let part_kind = part
            .and_then(|part| part.get("type"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if kind.contains("tool") || part_kind.contains("tool") {
            summary.tool_events += 1;
        }
        if kind == "error" || value.get("error").is_some_and(|error| !error.is_null()) {
            summary.errors.push(
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("responder error event")
                    .to_string(),
            );
        }
        if kind == "text"
            && let Some(text) = part
                .and_then(|part| part.get("text"))
                .and_then(Value::as_str)
        {
            summary.text.push_str(text);
        }
        if kind == "step_finish"
            && let Some(part) = part
        {
            summary.completions += 1;
            summary.finish = part
                .get("reason")
                .and_then(Value::as_str)
                .map(str::to_string);
            summary.cost = part.get("cost").and_then(Value::as_f64);
            summary.tokens = part.get("tokens").map(parse_tokens);
        }
    }
    summary
}

fn stdout_text(stdout: &str) -> String {
    parse_run_stream(stdout).text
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

pub struct MessageInfo {
    pub agent: String,
    pub provider: String,
    pub model: String,
    pub variant: Option<String>,
    pub assistant_messages: u64,
    pub tool_steps: u64,
    pub finish: Option<String>,
    pub error: Option<String>,
    pub tokens: TokenUsage,
    pub cost: f64,
}

const ASSISTANT_METADATA_TIMEOUT_SECS: u64 = 30;

fn fetch_assistant_message(
    opencode: &str,
    workspace: &Path,
    config: &Path,
    session: &str,
) -> Result<MessageInfo, GoalError> {
    let path = format!("/api/session/{session}/message?type=assistant&limit=8");
    let output = Command::new("timeout")
        .arg("-k")
        .arg("5")
        .arg("-s")
        .arg("KILL")
        .arg(ASSISTANT_METADATA_TIMEOUT_SECS.to_string())
        .arg(opencode)
        .args(["api", "get", &path])
        .current_dir(workspace)
        .env("PWD", workspace)
        .env("OPENCODE_CONFIG", config)
        .output()
        .map_err(GoalError::from)?;
    if !output.status.success() {
        return Err(GoalError::Invalid(
            "assistant message API call failed".into(),
        ));
    }
    let page: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| GoalError::Invalid(format!("message page: {error}")))?;
    let data = page
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| GoalError::Invalid("message page has no data array".into()))?;
    let assistant_messages = data.len() as u64;
    let message = data
        .first()
        .ok_or_else(|| GoalError::Invalid("no assistant message in session".into()))?;
    if message.get("type").and_then(Value::as_str) != Some("assistant") {
        return Err(GoalError::Invalid(
            "session message is not an assistant".into(),
        ));
    }
    let model = message.get("model").cloned().unwrap_or(Value::Null);
    let content = message
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut tool_steps = 0u64;
    for block in &content {
        let kind = block
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !matches!(kind, "text" | "reasoning") {
            tool_steps += 1;
        }
    }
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
        assistant_messages,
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

fn validate_answers_text(text: &str, run_id: &str) -> Result<(), GoalError> {
    let answers: ReplayAnswers = serde_json::from_str(text)
        .map_err(|error| GoalError::Invalid(format!("answer JSON: {error}")))?;
    if answers.schema != "qoredb-goals/replay-answers/v1" {
        return Err(GoalError::Invalid("answer schema mismatch".into()));
    }
    if answers.run_id != run_id {
        return Err(GoalError::Invalid("answer run_id mismatch".into()));
    }
    if answers.answers.is_empty() {
        return Err(GoalError::Invalid("answer set is empty".into()));
    }
    Ok(())
}
