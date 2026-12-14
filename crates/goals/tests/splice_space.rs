use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{fs, process::Command};

fn cli(command: &str, plan: &Value, status: i32) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("plan.json");
    let bytes = serde_json::to_vec(plan).unwrap();
    fs::write(&file, &bytes).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
        .args([command, "--plan"])
        .arg(&file)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(status),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    if status == 1 {
        assert!(out.stdout.is_empty() && !out.stderr.is_empty());
        return Value::Null;
    }
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["plan_sha256"], sha256_hex(&bytes));
    assert_eq!(report["qualification_evidence"], false);
    report
}

#[test]
fn late_edit_permission_and_deadline_are_independent() {
    let mut p = json!({"schema":"qoredb-goals/splice-space/v1","task":{"task":"example","failure_family":"position"},
        "base_bytes":100000,"pages":[1024,4096],"access":"Pinned","limit_ns":13896,"flight_ns":5297,
        "edits":[{"at":1,"remove":0,"insert":1},{"at":99999,"remove":1,"insert":0}]});
    let run = cli("splice-space", &p, 0);
    let first = &run["rows"][0];
    assert_eq!(first["price"]["opened_bytes"], 1696);
    assert_eq!(first["ready_ns"], 13896);
    assert_eq!(first["max_flight_ns"], 5297);
    assert_eq!(run["rows"][1]["max_flight_ns"], Value::Null);
    p["flight_ns"] = json!(5298);
    cli("splice-space", &p, 3);
    p["access"] = json!("Withdrawn");
    p["flight_ns"] = json!(0);
    let denied = cli("splice-space", &p, 3);
    assert_eq!(denied["rows"][0]["eligible"], false);
    p["edits"] = json!([{"at":0,"remove":100000,"insert":8}]);
    assert_eq!(cli("splice-space", &p, 0)["rows"][0]["frontier"], json!([]));
    p["pages"] = json!([0]);
    cli("splice-space", &p, 1);
    p["pages"] = json!([1, 1]);
    cli("splice-space", &p, 1);
}

#[test]
fn gap_costs_a_branch_even_with_a_free_layout_selector() {
    let mut p = json!({"schema":"qoredb-goals/field-space/v1","task":{"task":"example","failure_family":"column"},
        "records":8,"row_bytes":12500,"max_depth":16,"flight_ns":0,"limit_ns":13896});
    let r = cli("field-space", &p, 3);
    assert_eq!(r["covered"], 904);
    assert_eq!(r["min_trees"], 14);
    assert_eq!(r["full_capacity"][0], 1056);
    assert_eq!(r["tree"][4]["len"], 11596);
    p["row_bytes"] = json!(1056);
    assert_eq!(cli("field-space", &p, 0)["all"], true);
    p["row_bytes"] = json!(1057);
    assert_eq!(cli("field-space", &p, 3)["covered"], 904);
    p["limit_ns"] = json!(0);
    assert_eq!(cli("field-space", &p, 3)["min_trees"], Value::Null);
    p["max_depth"] = json!(17);
    cli("field-space", &p, 1);
}

#[test]
fn incomplete_takeover_cannot_be_repriced_as_a_miss() {
    let dir = tempfile::tempdir().unwrap();
    let study = dir.path().join("trial");
    let bin = env!("CARGO_BIN_EXE_splice-recovery");
    let result = Command::new(bin).arg(&study).output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["counts"]["cells"], 24);
    assert_eq!(report["counts"]["pairs"], 6);
    assert_eq!(report["counts"]["unknown"], 6);
    assert_eq!(report["counts"]["decided"], 18);
    let verify = || {
        Command::new(bin)
            .arg("verify")
            .arg(&study)
            .output()
            .unwrap()
    };
    assert!(verify().status.success());
    fs::remove_file(study.join("cases/case-009/vD/prior/base.bin")).unwrap();
    let invalid = verify();
    assert_eq!(invalid.status.code(), Some(1));
    let failure: Value = serde_json::from_slice(&invalid.stdout).unwrap();
    assert_eq!(failure["ok"], false);
    assert!(failure["error"].as_str().unwrap().contains("case-009"));
}
