use qoredb_goals::{canonical::sha256_hex, discovery::DesignNote};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const PLAN: &str = "../../docs/research/convergence-plan.json";
const SOURCES: &str = "../../docs/research/convergence-sources.json";
const DECISION: &[u8] = include_bytes!("../../../docs/research/convergence-062.json");

fn invoke(args: &[&str], success: bool) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
        .args(args)
        .arg("--json")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    let err = String::from_utf8(out.stderr).unwrap();
    assert_eq!(
        out.status.code(),
        Some(if success { 0 } else { 1 }),
        "{err}"
    );
    if success {
        String::from_utf8(out.stdout).unwrap()
    } else {
        assert!(out.stdout.is_empty() && !err.contains("panicked"), "{err}");
        err
    }
}

fn load(args: &[&str]) -> Value {
    serde_json::from_str(&invoke(args, true)).unwrap()
}

#[test]
fn reproduce_the_frozen_review_and_explain_the_hidden_constraints() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("review.json");
    let file = path.to_str().unwrap();
    let command = [
        "converge",
        "--plan",
        PLAN,
        "--sources",
        SOURCES,
        "--out",
        file,
    ];
    let receipt = load(&command);
    let bytes = fs::read(&path).unwrap();
    let decision: DesignNote = serde_json::from_slice(DECISION).unwrap();
    let plan = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(PLAN)).unwrap();
    decision.check_inputs(&plan, &bytes).unwrap();
    assert_eq!(receipt["sha256"], decision.evidence_sha256);
    assert_eq!(receipt["joint_model_survivors"], 0);
    assert_eq!(receipt["simulations"], 209664);
    invoke(&command, false);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let replay = |pin: &str, ok| {
        invoke(
            &[
                "verify-convergence",
                "--plan",
                PLAN,
                "--sources",
                SOURCES,
                "--report",
                file,
                "--sha256",
                pin,
            ],
            ok,
        )
    };
    let verified: Value = serde_json::from_str(&replay(&decision.evidence_sha256, true)).unwrap();
    assert_eq!(verified["verified"], true);
    let mut report: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(report["joint_minimal_ideal"], json!([19]));
    assert_eq!(
        report["joint_interventions"][19]["ideal"],
        json!(["decision", "media", "selection"])
    );
    assert_eq!(report["joint_interventions"][19]["surviving"], 12);
    let sample = load(&[
        "explain-convergence",
        "--plan",
        PLAN,
        "--sources",
        SOURCES,
        "--candidate",
        "indexed-array8-run-borrow-8-unit-foreground",
        "--scenario",
        "local-floor",
    ]);
    assert_eq!(sample["violations"], json!(["decision", "selection"]));
    assert_eq!(
        sample["minimal_ideal_relief"],
        json!([["decision", "media", "transfer", "selection"]])
    );
    report["experiments"][1]["modeled_controls"] = json!(["invented"]);
    let forged = serde_json::to_vec(&report).unwrap();
    fs::write(&path, &forged).unwrap();
    assert!(replay(&decision.evidence_sha256, false).contains("review digest changed"));
    assert!(replay(&sha256_hex(&forged), false).contains("does not reproduce"));
}
