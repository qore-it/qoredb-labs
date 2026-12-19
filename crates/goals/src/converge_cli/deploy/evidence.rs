//! Validate stored D026 evidence independently and derive its summary metrics.
use crate::check_store::process::sha256_file;
use qoredb_goals::GoalError;
use qoredb_goals::canonical::{is_sha256, sha256_hex};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::{ARMS, EVIDENCE_SCHEMA, MAX_JSON, fail, parse_json, read_regular};

mod arms;
mod bill;
mod verify;

const GROUPS: u64 = 12;
const PERIOD: u64 = 125_000_000;
const DEADLINE: u64 = 40_000_000;
const FINAL: u64 = 80;
const LOCAL_FILES: [&str; 8] = [
    "seal.json",
    "history.json",
    "mixed.json",
    "arm.json",
    "exams.json",
    "interrupt-9.json",
    "interrupt-10.json",
    "subscriber.json",
];
const COMMON_FILES: [&str; 5] = [
    "seed.json",
    "model.json",
    "calibration.json",
    "train.jsonl",
    "heldout.jsonl",
];
const EVIDENCE_KEYS: [&str; 14] = [
    "arms",
    "checks",
    "domain",
    "files",
    "head",
    "history",
    "inventory",
    "measured",
    "plan_sha256",
    "profile_sha256",
    "qualification_evidence",
    "representative",
    "schema",
    "seed",
];

pub(super) struct ArmEvidence {
    pub(super) report: Value,
    pub(super) exams: Vec<Value>,
    pub(super) summary: Value,
}

pub(super) struct EvidenceBundle {
    pub(super) evidence: Value,
    pub(super) evidence_sha: String,
    pub(super) files: BTreeMap<String, String>,
    pub(super) arms: Vec<ArmEvidence>,
    pub(super) history: String,
    pub(super) head: Value,
    pub(super) domain_id: Value,
    pub(super) inventory: Value,
    pub(super) checks: Vec<String>,
    pub(super) arms_summary: Value,
}

impl EvidenceBundle {
    pub(super) fn run_envelope(&self) -> Value {
        json!({
            "sha256": self.evidence_sha,
            "history": self.history,
            "arms": self.arms_summary,
            "qualification_evidence": false,
        })
    }
}

pub(super) fn object<'a>(value: &'a Value, label: &str) -> Result<&'a Value, GoalError> {
    if !value.is_object() {
        return Err(fail(format!("{label}: expected an object")));
    }
    Ok(value)
}

pub(super) fn array<'a>(value: &'a Value, label: &str) -> Result<&'a Vec<Value>, GoalError> {
    value
        .as_array()
        .ok_or_else(|| fail(format!("{label}: expected an array")))
}

pub(super) fn text<'a>(value: &'a Value, label: &str) -> Result<&'a str, GoalError> {
    value
        .as_str()
        .ok_or_else(|| fail(format!("{label}: expected a string")))
}

pub(super) fn number(value: &Value, label: &str) -> Result<u64, GoalError> {
    value
        .as_u64()
        .ok_or_else(|| fail(format!("{label}: expected an unsigned integer")))
}

fn add(value: u64, extra: u64, label: &str) -> Result<u64, GoalError> {
    value
        .checked_add(extra)
        .ok_or_else(|| fail(format!("{label}: counter overflow")))
}

fn exact_keys(value: &Value, keys: &[&str], label: &str) -> Result<(), GoalError> {
    let map = value
        .as_object()
        .ok_or_else(|| fail(format!("{label}: expected object")))?;
    if map.len() != keys.len() || keys.iter().any(|key| !map.contains_key(*key)) {
        return Err(fail(format!("{label}: unexpected field set")));
    }
    Ok(())
}

pub(super) fn check_tree(root: &Path) -> Result<(), GoalError> {
    let meta =
        fs::symlink_metadata(root).map_err(|error| fail(format!("evidence tree: {error}")))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(fail(
            "evidence root must be a real directory, not a symlink",
        ));
    }
    let mut stack = vec![root.to_path_buf()];
    let mut count = 0u64;
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            count += 1;
            if count > 500_000 {
                return Err(fail("evidence tree has too many entries"));
            }
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)?;
            if meta.file_type().is_symlink() {
                return Err(fail(format!(
                    "symlink not allowed in evidence: {}",
                    path.display()
                )));
            }
            if meta.is_dir() {
                stack.push(path);
            } else if !meta.is_file() {
                return Err(fail(format!(
                    "non-regular entry in evidence: {}",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

fn hash_regular(path: &Path, label: &str) -> Result<String, GoalError> {
    let meta = fs::symlink_metadata(path).map_err(|error| fail(format!("{label}: {error}")))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(fail(format!("{label}: expected a regular file")));
    }
    if meta.len() > MAX_JSON {
        return Err(fail(format!("{label}: oversized evidence")));
    }
    let (digest, length) = sha256_file(path)?;
    if length != meta.len() {
        return Err(fail(format!("{label}: changed while hashing")));
    }
    Ok(digest)
}

fn compute_files(root: &Path) -> Result<BTreeMap<String, String>, GoalError> {
    let mut files = BTreeMap::new();
    for name in COMMON_FILES {
        files.insert(name.to_string(), hash_regular(&root.join(name), name)?);
    }
    for arm in ARMS {
        for name in LOCAL_FILES {
            let relative = format!("{arm}/{name}");
            files.insert(
                relative.clone(),
                hash_regular(&root.join(&relative), &relative)?,
            );
        }
    }
    Ok(files)
}

fn read_json_at(root: &Path, relative: &str) -> Result<Value, GoalError> {
    let raw = read_regular(&root.join(relative), MAX_JSON, relative)?;
    parse_json(&raw, relative)
}

fn equivalence(reports: &[Value]) -> Result<String, GoalError> {
    let first = reports
        .first()
        .ok_or_else(|| fail("missing arm report for history equivalence"))?;
    let chain = |report: &Value| -> Result<Value, GoalError> {
        let reads = array(&report["published_reads"], "published_reads")?;
        if reads.len() < 36 {
            return Err(fail("short query transcript"));
        }
        let trace: Vec<Value> = reads
            .iter()
            .map(|row| {
                json!([
                    row["position"],
                    row["through"],
                    row["branch"],
                    row["answers"]
                ])
            })
            .collect();
        Ok(json!([
            report["config"],
            report["head"],
            report["inventory"],
            report["outcomes"],
            report["results"],
            report["observations"],
            report["subscriber"],
            trace
        ]))
    };
    let expected = chain(first)?;
    for report in &reports[1..] {
        if chain(report)? != expected {
            return Err(fail(format!(
                "{} diverged from the common history",
                report["arm"]
            )));
        }
    }
    Ok(sha256_hex(&serde_json::to_vec(&expected)?))
}

pub(super) fn validate_verify(verify: &Value, bundle: &EvidenceBundle) -> Result<(), GoalError> {
    verify::validate(verify, bundle)
}

pub(super) fn load(
    domain: &Path,
    plan_sha: &str,
    protocol_sha: &str,
) -> Result<EvidenceBundle, GoalError> {
    check_tree(domain)?;
    let raw = read_regular(&domain.join("evidence.json"), MAX_JSON, "evidence.json")?;
    let evidence_sha = sha256_hex(&raw);
    let evidence = parse_json(&raw, "evidence.json")?;
    exact_keys(&evidence, &EVIDENCE_KEYS, "evidence")?;
    if evidence["schema"] != json!(EVIDENCE_SCHEMA)
        || evidence["qualification_evidence"] != json!(false)
        || evidence["measured"] != json!(true)
        || evidence["representative"] != json!(false)
        || evidence["plan_sha256"] != json!(protocol_sha)
        || evidence["profile_sha256"] != json!(plan_sha)
    {
        return Err(fail("invalid evidence header or qualification boundary"));
    }
    let gate = qoredb_goals::qoredb_gate();
    let expected_checks: Vec<Value> = gate.checks.iter().map(|check| json!(check.id)).collect();
    if evidence["checks"] != json!(expected_checks) {
        return Err(fail("evidence check IDs differ from the QoreDB gate"));
    }
    let checks: Vec<String> = gate.checks.iter().map(|check| check.id.clone()).collect();

    let files = compute_files(domain)?;
    if evidence["files"] != serde_json::to_value(&files)? {
        return Err(fail("evidence file digests do not match stored files"));
    }
    if files.values().any(|digest| !is_sha256(digest)) {
        return Err(fail("invalid evidence file digest"));
    }

    let seed = read_json_at(domain, "seed.json")?;
    let seed_sha = text(&seed["sha256"], "seed sha256")?;
    let seed_config = object(&seed["config"], "seed config")?;
    if !is_sha256(seed_sha) || evidence["seed"] != json!(seed_sha) {
        return Err(fail("invalid seed seal digest"));
    }
    if seed["head"]["slot"] != json!(0)
        || seed["config"]["generation"] != json!(1)
        || seed["config"]["design"] != json!("Complete")
    {
        return Err(fail("unexpected genesis state"));
    }
    let profile: Value = parse_json(super::PLAN, "built-in domain-plan.json")?;
    let placement = &profile["placement"];
    if seed_config.get("placement") != Some(placement)
        || seed_config["domain"]
            .as_array()
            .is_none_or(|domain| domain.len() != 16)
    {
        return Err(fail(
            "seed configuration differs from the built-in domain plan",
        ));
    }
    if evidence["domain"] != seed_config["domain"] {
        return Err(fail("evidence domain differs from the seed domain"));
    }
    let domain_id = seed_config["domain"].clone();

    let mut arms = Vec::new();
    let mut reports = Vec::new();
    let mut summaries = Vec::new();
    for name in ARMS {
        let seal = read_json_at(domain, &format!("{name}/seal.json"))?;
        let report = read_json_at(domain, &format!("{name}/arm.json"))?;
        let mixed = read_json_at(domain, &format!("{name}/mixed.json"))?;
        let exams_value = read_json_at(domain, &format!("{name}/exams.json"))?;
        let exams = array(&exams_value, "exams")?.clone();
        let history_value = read_json_at(domain, &format!("{name}/history.json"))?;
        let history = array(&history_value, "history")?.clone();
        let source = arms::Source {
            seed_config,
            files: &files,
        };
        let summary = arms::validate_arm(name, &report, &seal, &mixed, &exams, &history, &source)?;
        summaries.push(summary.clone());
        reports.push(report.clone());
        arms.push(ArmEvidence {
            report,
            exams,
            summary,
        });
    }
    let expected_arms = Value::Array(summaries);
    if evidence["arms"] != expected_arms {
        return Err(fail("evidence arm summaries disagree with stored reports"));
    }
    let history = equivalence(&reports)?;
    if evidence["history"] != json!(history) {
        return Err(fail(
            "evidence history digest disagrees with arm transcripts",
        ));
    }
    let first = &reports[0];
    for report in &reports[1..] {
        if report["config"] != first["config"]
            || report["head"] != first["head"]
            || report["inventory"] != first["inventory"]
        {
            return Err(fail("arm lineages are not the same three named subjects"));
        }
    }
    let inventory = first["inventory"].clone();
    if evidence["inventory"] != inventory
        || evidence["head"] != first["head"]
        || inventory["positions"] != json!(FINAL)
    {
        return Err(fail(
            "evidence head or inventory disagrees with arm reports",
        ));
    }
    Ok(EvidenceBundle {
        evidence,
        evidence_sha,
        files,
        arms,
        history,
        head: first["head"].clone(),
        domain_id,
        inventory,
        checks,
        arms_summary: expected_arms,
    })
}
