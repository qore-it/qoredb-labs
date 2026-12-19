//! Bind a reproduced review to a pinned local service and a fresh restore.

mod evidence;
mod model;
#[cfg(test)]
mod tests;

use crate::check_store::process::{Meter, run_json, sha256_file, trusted_binary};
use crate::records::required;
use qoredb_goals::GoalError;
use qoredb_goals::canonical::{is_sha256, sha256_hex};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

pub(super) const SCHEMA: &str = "qoredb-goals/convergence-deployment/v1";
pub(super) const REVIEW_SCHEMA: &str = "qoredb-goals/convergence/v1";
pub(super) const EVIDENCE_SCHEMA: &str = "qoredb-domain/evidence/v1";
pub(super) const ARMS: [&str; 3] = ["Native", "Renewable", "Learned"];
const PLAN: &[u8] = include_bytes!("../../../../docs/research/domain-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/domain-protocol.md");
const PLAN_TIMEOUT: Duration = Duration::from_secs(30);
const RUN_TIMEOUT: Duration = Duration::from_secs(3600);
const VERIFY_TIMEOUT: Duration = Duration::from_secs(3600);
const MAX_JSON: u64 = 16 * 1024 * 1024;
const MAX_DEPLOYMENT: u64 = 4 * 1024 * 1024;

pub(super) fn fail(message: impl Into<String>) -> GoalError {
    GoalError::Invalid(message.into())
}

pub(super) fn path_no_traversal(raw: &str, flag: &str) -> Result<PathBuf, GoalError> {
    if raw.is_empty() {
        return Err(fail(format!("--{flag} must not be empty")));
    }
    let path = Path::new(raw);
    if path
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(fail(format!("--{flag} must not contain '..' traversal")));
    }
    Ok(path.to_path_buf())
}

pub(super) fn path_text<'a>(path: &'a Path, label: &str) -> Result<&'a str, GoalError> {
    path.to_str()
        .ok_or_else(|| fail(format!("{label} is not valid UTF-8")))
}

fn pin(cli: &crate::Cli, flag: &str) -> Result<String, GoalError> {
    let value = required(cli, flag)?;
    if !is_sha256(value) {
        return Err(fail(format!("--{flag} must be a lowercase SHA-256 digest")));
    }
    Ok(value.to_string())
}

fn trusted(cli: &crate::Cli) -> Result<(PathBuf, String, u64), GoalError> {
    let (path, expected_len) = trusted_binary(required(cli, "bin")?)?;
    let (digest, length) = sha256_file(&path)?;
    let wanted = pin(cli, "bin-sha256")?;
    if digest != wanted || length != expected_len {
        return Err(fail("--bin does not match --bin-sha256"));
    }
    Ok((path, digest, length))
}

fn unchanged(path: &Path, digest: &str, length: u64) -> Result<(), GoalError> {
    match sha256_file(path) {
        Ok((now, size)) if now.as_str() == digest && size == length => Ok(()),
        _ => Err(fail("--bin changed during execution")),
    }
}

fn fresh_directory(raw: &str, flag: &str) -> Result<PathBuf, GoalError> {
    let path = path_no_traversal(raw, flag)?;
    match fs::symlink_metadata(&path) {
        Ok(_) => return Err(fail(format!("--{flag} must name a fresh directory"))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = path
        .parent()
        .filter(|part| !part.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let meta = fs::symlink_metadata(parent)
        .map_err(|error| fail(format!("--{flag} parent is not a directory: {error}")))?;
    if !meta.is_dir() {
        return Err(fail(format!("--{flag} parent is not a directory")));
    }
    fs::create_dir(&path)
        .map_err(|error| fail(format!("--{flag} must name a fresh directory: {error}")))?;
    let created = fs::symlink_metadata(&path)?;
    if !created.is_dir() || created.file_type().is_symlink() {
        return Err(fail(format!("--{flag} did not create a real directory")));
    }
    Ok(path.canonicalize()?)
}

fn existing_directory(raw: &str, flag: &str) -> Result<PathBuf, GoalError> {
    let path = path_no_traversal(raw, flag)?;
    let meta = fs::symlink_metadata(&path)
        .map_err(|error| fail(format!("--{flag} is not a stored directory: {error}")))?;
    if !meta.is_dir() {
        return Err(fail(format!(
            "--{flag} must be a real directory, not a symlink"
        )));
    }
    Ok(path.canonicalize()?)
}

fn fresh_scratch(raw: &str, work: &Path) -> Result<PathBuf, GoalError> {
    let path = path_no_traversal(raw, "scratch")?;
    match fs::symlink_metadata(&path) {
        Ok(_) => return Err(fail("--scratch must name a fresh directory")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = path
        .parent()
        .filter(|part| !part.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let meta = fs::symlink_metadata(parent)
        .map_err(|error| fail(format!("--scratch parent is not a directory: {error}")))?;
    if !meta.is_dir() {
        return Err(fail("--scratch parent must be a real directory"));
    }
    let parent = parent.canonicalize()?;
    if parent.starts_with(work) {
        return Err(fail("--scratch must be external to --work"));
    }
    let name = path
        .file_name()
        .ok_or_else(|| fail("--scratch must name a directory"))?;
    let resolved = parent.join(name);
    if resolved.starts_with(work) {
        return Err(fail("--scratch must be external to --work"));
    }
    Ok(resolved)
}

pub(super) fn read_regular(path: &Path, max: u64, label: &str) -> Result<Vec<u8>, GoalError> {
    let meta = fs::symlink_metadata(path).map_err(|error| fail(format!("{label}: {error}")))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(fail(format!(
            "{label}: expected a regular file, not a symlink"
        )));
    }
    if meta.len() > max {
        return Err(fail(format!("{label}: exceeds {max} bytes")));
    }
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    (&mut file).take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max || bytes.len() as u64 != meta.len() {
        return Err(fail(format!("{label}: changed while reading")));
    }
    Ok(bytes)
}

pub(super) fn write_new(path: &Path, bytes: &[u8]) -> Result<(), GoalError> {
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| fail(format!("cannot create {}: {error}", path.display())))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub(super) fn parse_json(bytes: &[u8], label: &str) -> Result<Value, GoalError> {
    serde_json::from_slice(bytes).map_err(|error| fail(format!("{label}: {error}")))
}

pub(super) fn require_exact(stored: &[u8], expected: &[u8]) -> Result<(), GoalError> {
    if stored != expected {
        return Err(fail(
            "stored deployment differs from deterministic recomputation from stored evidence and fresh verify",
        ));
    }
    Ok(())
}

fn check_plan(binary: &Path, meter: &mut Meter) -> Result<(), GoalError> {
    let profile: Value = serde_json::from_slice(PLAN)?;
    let expected = json!({
        "profile": profile,
        "plan_sha256": sha256_hex(PLAN),
        "protocol_sha256": sha256_hex(PROTOCOL),
    });
    let args = vec!["plan".to_string()];
    let (value, _) = run_json(meter, binary, &args, PLAN_TIMEOUT, 0)?;
    if value != expected {
        return Err(fail(
            "reference plan differs from the built-in docs/research/domain-plan.json and domain-protocol.md digests/profile",
        ));
    }
    Ok(())
}

fn trial(cli: &crate::Cli, review: &Value, review_sha: &str) -> Result<Value, GoalError> {
    let (binary, bin_sha, bin_bytes) = trusted(cli)?;
    let work = fresh_directory(required(cli, "work")?, "work")?;
    let plan_sha = sha256_hex(PLAN);
    let protocol_sha = sha256_hex(PROTOCOL);
    let mut meter = Meter::default();
    check_plan(&binary, &mut meter)?;

    let domain = work.join("domain");
    let domain_text = path_text(&domain, "domain")?.to_string();
    let run_args = vec![
        "run".to_string(),
        "--generated".to_string(),
        domain_text.clone(),
    ];
    let (run_out, _) = run_json(&mut meter, &binary, &run_args, RUN_TIMEOUT, 0)?;
    if run_out
        .get("qualification_evidence")
        .and_then(Value::as_bool)
        != Some(false)
    {
        return Err(fail("reference run claimed qualification evidence"));
    }
    let run_sha = run_out
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|digest| is_sha256(digest))
        .ok_or_else(|| fail("reference run has no SHA-256 evidence digest"))?
        .to_string();
    let domain_meta = fs::symlink_metadata(&domain)?;
    if !domain_meta.is_dir() || domain_meta.file_type().is_symlink() {
        return Err(fail("reference run did not create a real domain directory"));
    }
    evidence::check_tree(&domain)?;
    let raw = read_regular(&domain.join("evidence.json"), MAX_JSON, "evidence.json")?;
    if sha256_hex(&raw) != run_sha {
        return Err(fail(
            "reference run digest differs from stored evidence.json",
        ));
    }

    let restore = work.join("restore");
    let restore_text = path_text(&restore, "restore")?.to_string();
    let verify_args = vec![
        "verify".to_string(),
        domain_text,
        run_sha.clone(),
        restore_text,
    ];
    let (verify_out, _) = run_json(&mut meter, &binary, &verify_args, VERIFY_TIMEOUT, 0)?;
    unchanged(&binary, &bin_sha, bin_bytes)?;
    let raw_after = read_regular(&domain.join("evidence.json"), MAX_JSON, "evidence.json")?;
    if sha256_hex(&raw_after) != run_sha {
        return Err(fail("evidence.json changed during verification"));
    }

    let bundle = evidence::load(&domain, &plan_sha, &protocol_sha)?;
    if bundle.evidence_sha != run_sha {
        return Err(fail("reconciled evidence digest differs from run output"));
    }
    if run_out != bundle.run_envelope() {
        return Err(fail(
            "reference run output does not match reconciled evidence",
        ));
    }
    let built = model::build(
        review,
        review_sha,
        &bin_sha,
        bin_bytes,
        &bundle,
        &verify_out,
    )?;
    let deployment = work.join("deployment.json");
    if built.bytes.len() as u64 > MAX_DEPLOYMENT {
        return Err(fail("deployment record exceeds 4 MiB"));
    }
    write_new(&deployment, &built.bytes)?;
    let digest = sha256_hex(&built.bytes);
    Ok(model::envelope(&built.value, &digest, &cli.command, &meter))
}

fn verify_trial(cli: &crate::Cli, review: &Value, review_sha: &str) -> Result<Value, GoalError> {
    let (binary, bin_sha, bin_bytes) = trusted(cli)?;
    let trial_sha = pin(cli, "trial-sha256")?;
    let work = existing_directory(required(cli, "work")?, "work")?;
    let raw = read_regular(
        &work.join("deployment.json"),
        MAX_DEPLOYMENT,
        "deployment.json",
    )?;
    if sha256_hex(&raw) != trial_sha {
        return Err(fail("deployment.json does not match --trial-sha256"));
    }
    let stored = parse_json(&raw, "deployment.json")?;
    if stored["schema"] != json!(SCHEMA) || stored["qualification_evidence"] != json!(false) {
        return Err(fail(
            "stored deployment schema or qualification claim is invalid",
        ));
    }
    if stored["linkage"]["review_sha256"] != json!(review_sha) {
        return Err(fail("stored deployment does not link this review SHA-256"));
    }

    let domain = work.join("domain");
    let domain_meta = fs::symlink_metadata(&domain)
        .map_err(|error| fail(format!("stored domain is missing: {error}")))?;
    if !domain_meta.is_dir() {
        return Err(fail(
            "stored domain must be a real directory, not a symlink",
        ));
    }
    evidence::check_tree(&domain)?;
    let raw_evidence = read_regular(&domain.join("evidence.json"), MAX_JSON, "evidence.json")?;
    let evidence_sha = sha256_hex(&raw_evidence);
    if stored["linkage"]["evidence_sha256"] != json!(evidence_sha) {
        return Err(fail(
            "stored evidence digest differs from stored deployment",
        ));
    }
    let plan_sha = sha256_hex(PLAN);
    let protocol_sha = sha256_hex(PROTOCOL);
    let bundle = evidence::load(&domain, &plan_sha, &protocol_sha)?;
    if bundle.evidence_sha != evidence_sha {
        return Err(fail("stored evidence digest changed while reading"));
    }

    let scratch = fresh_scratch(required(cli, "scratch")?, &work)?;
    let domain_text = path_text(&domain, "domain")?.to_string();
    let scratch_text = path_text(&scratch, "scratch")?.to_string();
    let verify_args = vec![
        "verify".to_string(),
        domain_text,
        evidence_sha.clone(),
        scratch_text,
    ];
    let mut meter = Meter::default();
    let (verify_out, _) = run_json(&mut meter, &binary, &verify_args, VERIFY_TIMEOUT, 0)?;
    unchanged(&binary, &bin_sha, bin_bytes)?;
    if read_regular(&domain.join("evidence.json"), MAX_JSON, "evidence.json")? != raw_evidence {
        return Err(fail("evidence changed during restore"));
    }

    let built = model::build(
        review,
        review_sha,
        &bin_sha,
        bin_bytes,
        &bundle,
        &verify_out,
    )?;
    require_exact(&raw, &built.bytes)?;
    Ok(model::envelope(
        &built.value,
        &trial_sha,
        &cli.command,
        &meter,
    ))
}

pub(super) fn execute(
    cli: &crate::Cli,
    review: &Value,
    review_sha256: &str,
) -> Result<Value, GoalError> {
    model::validate_review(review, review_sha256)?;
    match cli.command.as_str() {
        "trial-convergence" => trial(cli, review, review_sha256),
        "verify-convergence-trial" => verify_trial(cli, review, review_sha256),
        other => Err(fail(format!("deploy does not handle command {other}"))),
    }
}
