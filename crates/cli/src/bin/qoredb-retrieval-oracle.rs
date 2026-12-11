//! Deterministic fixture oracle for retrieval-pilot cases.
//!
//! It executes the QoreDB engine API and a fixed scheduling rule set over
//! operator-written scenarios. It never runs candidate answers, never calls a
//! model and never reads a reference or answers file.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

mod engine_cases;
#[path = "qoredb-retrieval-oracle/reasoning.rs"]
mod reasoning;
mod scheduling;

const CASES_SCHEMA: &str = "qoredb-retrieval/cases/v1";
const REASONING_CASES_SCHEMA: &str = "qoredb-reasoning/cases/v1";
const ANSWERS_SCHEMA: &str = "qoredb-retrieval/oracle-answers/v1";
const AUDIT_SCHEMA: &str = "qoredb-retrieval/oracle-audit/v1";
const TYPED_ANSWERS_SCHEMA: &str = "qoredb-reasoning/typed-answers/v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseFile {
    schema: String,
    cases: Vec<CaseSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseSpec {
    case_id: String,
    domain: String,
    #[allow(dead_code)]
    family: String,
    #[allow(dead_code)]
    split: String,
    #[allow(dead_code)]
    query: String,
    #[allow(dead_code)]
    gold_phrase: String,
    scenario: Value,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswerRow {
    case_id: String,
    domain: String,
    probe: String,
    answer: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswersFile {
    schema: String,
    cases: Vec<AnswerRow>,
    digest: String,
}

#[derive(Serialize)]
struct AuditRow {
    case_id: String,
    domain: String,
    probe: String,
}

#[derive(Serialize)]
struct AuditFile {
    schema: String,
    executed: usize,
    qoredb: usize,
    scheduling: usize,
    answers_digest: String,
    cases: Vec<AuditRow>,
}

#[derive(Serialize)]
struct TypedRow {
    case_id: String,
    domain: String,
    probe: String,
    answer: reasoning::TypedAnswer,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("qoredb-retrieval-oracle: {error}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let mut cases: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut audit: Option<PathBuf> = None;
    let mut reasoning_out: Option<PathBuf> = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let value = iter
            .next()
            .ok_or_else(|| format!("{arg} requires a value"))?;
        let slot = match arg.as_str() {
            "--cases" => &mut cases,
            "--out" => &mut out,
            "--audit" => &mut audit,
            "--reasoning-out" => &mut reasoning_out,
            other => return Err(format!("unexpected argument {other}")),
        };
        if slot.replace(PathBuf::from(value)).is_some() {
            return Err(format!("{arg} supplied more than once"));
        }
    }
    let cases = cases.ok_or("missing --cases")?;
    let out = out.ok_or("missing --out")?;

    let bytes = read_bytes(&cases)?;
    let file: CaseFile =
        serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", cases.display()))?;
    if file.schema != CASES_SCHEMA && file.schema != REASONING_CASES_SCHEMA {
        return Err(format!(
            "cases schema must be {CASES_SCHEMA} or {REASONING_CASES_SCHEMA}"
        ));
    }
    if file.cases.is_empty() {
        return Err("cases file has no cases".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut rows = Vec::with_capacity(file.cases.len());
    let mut audit_rows = Vec::with_capacity(file.cases.len());
    let mut typed_rows = Vec::with_capacity(file.cases.len());
    for case in &file.cases {
        if case.case_id.is_empty() || case.case_id.len() > 256 {
            return Err("case_id must have 1..=256 bytes".into());
        }
        if !seen.insert(case.case_id.clone()) {
            return Err(format!("duplicate case_id {}", case.case_id));
        }
        let (probe, answer) = match case.domain.as_str() {
            "qoredb" => engine_cases::answer(case.scenario.clone())
                .map_err(|error| format!("case {}: {error}", case.case_id))?,
            "scheduling" => scheduling::answer(case.scenario.clone())
                .map_err(|error| format!("case {}: {error}", case.case_id))?,
            other => {
                return Err(format!("case {}: unsupported domain {other}", case.case_id));
            }
        };
        if answer.is_empty() {
            return Err(format!(
                "case {}: oracle produced an empty answer",
                case.case_id
            ));
        }
        if reasoning_out.is_some() {
            let typed = reasoning::project(&probe, &case.scenario, &answer)
                .map_err(|error| format!("case {}: {error}", case.case_id))?;
            typed_rows.push(TypedRow {
                case_id: case.case_id.clone(),
                domain: case.domain.clone(),
                probe: probe.clone(),
                answer: typed,
            });
        }
        rows.push(AnswerRow {
            case_id: case.case_id.clone(),
            domain: case.domain.clone(),
            probe: probe.clone(),
            answer,
        });
        audit_rows.push(AuditRow {
            case_id: case.case_id.clone(),
            domain: case.domain.clone(),
            probe,
        });
    }
    let canonical = serde_json::to_string(&rows).map_err(|error| error.to_string())?;
    let digest = sha256_hex(canonical.as_bytes());
    let answers = AnswersFile {
        schema: ANSWERS_SCHEMA.into(),
        cases: rows,
        digest: digest.clone(),
    };
    write_json(&out, &answers)?;

    if let Some(path) = reasoning_out {
        let typed = serde_json::json!({
            "schema": TYPED_ANSWERS_SCHEMA,
            "cases": typed_rows,
        });
        write_json(&path, &typed)?;
    }

    if let Some(path) = audit {
        let qoredb = audit_rows
            .iter()
            .filter(|row| row.domain == "qoredb")
            .count();
        let scheduling = audit_rows.len() - qoredb;
        let audit_file = AuditFile {
            schema: AUDIT_SCHEMA.into(),
            executed: audit_rows.len(),
            qoredb,
            scheduling,
            answers_digest: digest,
            cases: audit_rows,
        };
        write_json(&path, &audit_file)?;
    }
    println!("executed {} cases into {}", file.cases.len(), out.display());
    Ok(())
}

fn read_bytes(path: &std::path::Path) -> Result<Vec<u8>, String> {
    const MAX: u64 = 4 * 1024 * 1024;
    let metadata = fs::metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.len() > MAX {
        return Err(format!("{} exceeds 4 MiB", path.display()));
    }
    fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn write_json<T: Serialize>(path: &std::path::Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    fs::write(
        path,
        serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("{}: {error}", path.display()))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest.as_slice() {
        use std::fmt::Write as _;
        write!(out, "{byte:02x}").expect("writing to String cannot fail");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use qoredb::{CommitRequest, Selector, Store, StoreOptions};
    use serde_json::json;

    fn sample_cases() -> serde_json::Value {
        json!({
            "schema": CASES_SCHEMA,
            "cases": [
                {
                    "case_id": "q-delete",
                    "domain": "qoredb",
                    "family": "deletion-latest",
                    "split": "train",
                    "query": "What does the latest point read return?",
                    "gold_phrase": "the latest point read reports deleted",
                    "scenario": {
                        "kind": "event_log",
                        "requests": [
                            {"request_id": "r1", "mutations": [{"entity": "msg/a", "event_time": 10, "operation": {"kind": "put", "payload": "red"}}]},
                            {"request_id": "r2", "mutations": [{"entity": "msg/a", "event_time": 20, "operation": {"kind": "put", "payload": "blue"}}]},
                            {"request_id": "r3", "mutations": [{"entity": "msg/a", "event_time": 30, "operation": {"kind": "delete", "reason": "policy"}}]}
                        ],
                        "probe": {"kind": "latest_payload", "entity": "msg/a"}
                    }
                },
                {
                    "case_id": "s-boundary",
                    "domain": "scheduling",
                    "family": "end-exclusive",
                    "split": "holdout",
                    "query": "Is R1 booked at minute 130?",
                    "gold_phrase": "R1 is free at minute 130",
                    "scenario": {
                        "kind": "schedule",
                        "bookings": [{"resource": "R1", "start": 100, "end": 130}],
                        "probe": {"kind": "boundary_status", "resource": "R1", "at": 130}
                    }
                }
            ]
        })
    }

    #[test]
    fn cli_writes_answers_and_audit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cases = dir.path().join("cases.json");
        let out = dir.path().join("answers.json");
        let audit = dir.path().join("audit.json");
        fs::write(&cases, serde_json::to_vec(&sample_cases()).unwrap()).unwrap();
        run(&[
            "--cases".into(),
            cases.display().to_string(),
            "--out".into(),
            out.display().to_string(),
            "--audit".into(),
            audit.display().to_string(),
        ])
        .expect("run");
        let answers: AnswersFile =
            serde_json::from_slice(&fs::read(&out).unwrap()).expect("answers");
        assert_eq!(answers.cases.len(), 2);
        assert_eq!(answers.cases[0].answer, "deleted");
        assert_eq!(answers.cases[1].answer, "free");
        assert_eq!(
            answers.digest,
            sha256_hex(serde_json::to_string(&answers.cases).unwrap().as_bytes())
        );
        let audit_file: serde_json::Value =
            serde_json::from_slice(&fs::read(&audit).unwrap()).expect("audit");
        assert_eq!(audit_file["executed"], 2);
    }

    #[test]
    fn cli_rejects_unknown_domain_and_probe() {
        let dir = tempfile::tempdir().expect("tempdir");
        let out = dir.path().join("answers.json");
        let mut value = sample_cases();
        value["cases"][0]["domain"] = json!("other");
        let cases = dir.path().join("bad-domain.json");
        fs::write(&cases, serde_json::to_vec(&value).unwrap()).unwrap();
        let error = run(&[
            "--cases".into(),
            cases.display().to_string(),
            "--out".into(),
            out.display().to_string(),
        ])
        .expect_err("domain");
        assert!(error.contains("unsupported domain"));
        assert!(error.contains("q-delete"));

        let mut value = sample_cases();
        value["cases"][0]["scenario"]["probe"]["kind"] = json!("not_a_probe");
        let cases = dir.path().join("bad-probe.json");
        fs::write(&cases, serde_json::to_vec(&value).unwrap()).unwrap();
        let error = run(&[
            "--cases".into(),
            cases.display().to_string(),
            "--out".into(),
            out.display().to_string(),
        ])
        .expect_err("probe");
        assert!(error.contains("q-delete"));
    }

    #[test]
    fn direct_engine_probe_matches_oracle() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store_path = dir.path().join("store");
        let mut store = Store::create(&store_path, StoreOptions::default()).expect("create");
        let requests: Vec<CommitRequest> = serde_json::from_value(json!([
            {"request_id": "r1", "mutations": [{"entity": "msg/a", "event_time": 10, "operation": {"kind": "put", "payload": "red"}}]},
            {"request_id": "r2", "mutations": [{"entity": "msg/a", "event_time": 20, "operation": {"kind": "put", "payload": "blue"}}]},
            {"request_id": "r3", "mutations": [{"entity": "msg/a", "event_time": 30, "operation": {"kind": "delete", "reason": "policy"}}]}
        ]))
        .expect("requests");
        for request in &requests {
            store.commit(request).expect("commit");
        }
        let cut = store.pin(None).expect("pin");
        let latest = store
            .point(cut, "msg/a", Selector::Latest)
            .expect("point")
            .expect("version");
        assert!(latest.operation.is_deleted());
        let (marker, content) = store
            .deleted_content(cut, "msg/a")
            .expect("deleted content")
            .expect("view");
        assert!(marker.operation.is_deleted());
        assert_eq!(content.expect("content").operation.payload(), Some("blue"));
    }
}
