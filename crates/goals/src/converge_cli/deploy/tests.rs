use super::evidence::{self, ArmEvidence, EvidenceBundle};
use super::model;
use super::{
    ARMS, REVIEW_SCHEMA, fresh_directory, fresh_scratch, path_no_traversal, read_regular,
    require_exact, trusted, write_new,
};
use crate::check_store::process::sha256_file;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;

fn digest(ch: char) -> String {
    std::iter::repeat_n(ch, 64).collect()
}

fn review(controls: &[&str]) -> Value {
    json!({
        "schema": REVIEW_SCHEMA,
        "qualification_evidence": false,
        "experiments": [
            {"arm": "Native", "modeled_controls": controls},
            {"arm": "Renewable", "modeled_controls": []},
            {"arm": "Learned", "modeled_controls": ["automatic actions and rollback"]},
        ],
    })
}

fn fake_bundle() -> EvidenceBundle {
    let arms = ARMS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, name)| {
            let projection = if name == "Native" {
                json!([])
            } else {
                Value::Array(
                    (0..3)
                        .map(
                            |_| json!({"selected": {"generation": 1}, "retired": [], "active": {}}),
                        )
                        .collect(),
                )
            };
            ArmEvidence {
                report: json!({
                    "seal": digest(char::from(b'a' + index as u8)),
                    "projection": projection,
                }),
                exams: vec![json!({}); 49],
                summary: json!({}),
            }
        })
        .collect();
    EvidenceBundle {
        evidence: json!({}),
        evidence_sha: digest('d'),
        files: BTreeMap::new(),
        arms,
        history: digest('c'),
        head: json!({}),
        domain_id: Value::Array(vec![json!(0); 16]),
        inventory: json!({"positions": 80}),
        checks: vec![],
        arms_summary: json!([]),
    }
}

fn fake_verify(bundle: &EvidenceBundle) -> Value {
    let mut restored = Vec::new();
    for (index, name) in ARMS.iter().copied().enumerate() {
        let loss = if name == "Native" {
            Value::Null
        } else {
            Value::Array(
                (0..3)
                    .map(|branch| {
                        json!({
                            "branch": branch,
                            "from": 1,
                            "to": 2,
                            "cuts": [8, 24],
                            "missing_refused": true,
                            "old_refused": true,
                            "forged_refused": true,
                        })
                    })
                    .collect(),
            )
        };
        restored.push(json!({
            "name": name,
            "positions": 80,
            "exams": 49,
            "retry": 10,
            "seal": bundle.arms[index].report["seal"].clone(),
            "screen_sha256": digest('e'),
            "index_loss": loss,
        }));
    }
    json!({
        "ok": true,
        "qualification_evidence": false,
        "sha256": bundle.evidence_sha,
        "history": bundle.history,
        "restored": restored,
    })
}

fn cli(command: &str, flags: &[(&str, &str)]) -> crate::Cli {
    crate::Cli {
        command: command.to_string(),
        flags: flags
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
        json: true,
    }
}

#[test]
fn review_requires_ordered_arms_and_rejects_false_qualification() {
    let valid = review(&["mixed ack deadline", "recovery"]);
    assert!(model::validate_review(&valid, &digest('a')).is_ok());

    let mut reordered = valid.clone();
    let rows = reordered["experiments"].as_array_mut().unwrap();
    rows.swap(0, 1);
    assert!(model::validate_review(&reordered, &digest('a')).is_err());

    let mut claimed = valid.clone();
    claimed["qualification_evidence"] = json!(true);
    assert!(model::validate_review(&claimed, &digest('a')).is_err());

    let mut accepted = valid.clone();
    accepted["qualified"] = json!(true);
    assert!(model::validate_review(&accepted, &digest('a')).is_err());

    let mut duplicated = valid;
    duplicated["experiments"][0]["modeled_controls"] = json!(["cost", "cost"]);
    assert!(model::validate_review(&duplicated, &digest('a')).is_err());
    assert!(model::validate_review(&review(&[]), &digest('A')).is_err());
}

#[test]
fn fake_verify_claims_and_reordered_restores_are_rejected() {
    let bundle = fake_bundle();
    let valid = fake_verify(&bundle);
    assert!(evidence::validate_verify(&valid, &bundle).is_ok());

    let mut failed = valid.clone();
    failed["ok"] = json!(false);
    assert!(evidence::validate_verify(&failed, &bundle).is_err());

    let mut claimed = valid.clone();
    claimed["qualification_evidence"] = json!(true);
    assert!(evidence::validate_verify(&claimed, &bundle).is_err());

    let mut extra = valid.clone();
    extra["qualified"] = json!(true);
    assert!(evidence::validate_verify(&extra, &bundle).is_err());

    let mut reordered = valid.clone();
    reordered["restored"].as_array_mut().unwrap().swap(0, 1);
    assert!(evidence::validate_verify(&reordered, &bundle).is_err());

    let mut changed = valid;
    changed["restored"][0]["screen_sha256"] = json!("mutation");
    assert!(evidence::validate_verify(&changed, &bundle).is_err());
}

#[test]
fn empty_modeled_mapping_is_preserved_when_nothing_fits() {
    let report = json!({
        "rows":[{"id":"cost","design":{"serving":"run"}}],
        "scenarios":[{"scenario":{"id":"a"},"pareto":["cost"]}]
    });
    let empty = model::control_mapping(&report, "Renewable", &[]).unwrap();
    assert_eq!(empty["mappings"], json!({}));
    let ids = ["cost".to_string()];
    assert!(model::control_mapping(&report, "Renewable", &ids).is_err());
    assert!(model::control_mapping(&report, "Native", &["other".to_string()]).is_err());
    let mapped = model::control_mapping(&report, "Native", &ids).unwrap();
    assert_eq!(mapped["mappings"]["cost"]["scenarios"], json!(["a"]));
    assert_eq!(mapped["candidate_implemented"], false);
}

#[test]
fn trusted_binary_pin_rejects_fake_and_changed_binary() {
    let temp = tempfile::tempdir().unwrap();
    let fake = temp.path().join("fake-reference");
    fs::write(&fake, b"not a reference binary").unwrap();
    let path = fake.to_str().unwrap();
    let (digest, _) = sha256_file(&fake).unwrap();
    let good = cli(
        "trial-convergence",
        &[("bin", path), ("bin-sha256", digest.as_str())],
    );
    assert!(trusted(&good).is_err());
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(trusted(&good).is_ok());

    let wrong = if let Some(rest) = digest.strip_prefix('0') {
        format!("1{rest}")
    } else {
        format!("0{}", &digest[1..])
    };
    let mismatch = cli(
        "trial-convergence",
        &[("bin", path), ("bin-sha256", wrong.as_str())],
    );
    assert!(trusted(&mismatch).is_err());

    fs::set_permissions(&fake, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(trusted(&good).is_err());
}

#[test]
fn mutation_traversal_and_symlink_are_rejected_without_overwrite() {
    assert!(require_exact(b"{}", b"{}").is_ok());
    assert!(require_exact(b"{}", b"{} ").is_err());
    assert!(path_no_traversal("../escape", "work").is_err());
    assert!(path_no_traversal("safe/work", "work").is_ok());

    let temp = tempfile::tempdir().unwrap();
    let work_raw = temp.path().join("work");
    let work = fresh_directory(work_raw.to_str().unwrap(), "work").unwrap();
    assert!(fresh_directory(work_raw.to_str().unwrap(), "work").is_err());
    assert!(fresh_scratch(work.join("scratch").to_str().unwrap(), &work).is_err());
    let scratch = fresh_scratch(temp.path().join("scratch").to_str().unwrap(), &work).unwrap();
    assert!(!scratch.starts_with(&work));
    assert!(scratch.ends_with("scratch"));

    let deployment = work.join("deployment.json");
    write_new(&deployment, b"{}").unwrap();
    assert!(write_new(&deployment, b"{}").is_err());
    assert_eq!(fs::read(&deployment).unwrap(), b"{}");

    let domain = work.join("domain");
    fs::create_dir(&domain).unwrap();
    let target = work.join("outside.json");
    fs::write(&target, b"secret").unwrap();
    let link = domain.join("link");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(evidence::check_tree(&domain).is_err());
    assert!(read_regular(&link, 1024, "link").is_err());
}
