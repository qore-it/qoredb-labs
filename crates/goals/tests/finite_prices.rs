use qoredb_goals::{canonical::sha256_hex, discovery::DesignNote};
use serde_json::{Value, json};
use std::{fs, process::Command};

#[path = "causal_checks/replay.rs"]
mod causal_checks;
#[path = "lifecycle_prices/replay.rs"]
mod lifecycle;
#[path = "native_checks/replay.rs"]
mod native_checks;
#[path = "finite_prices/upstream.rs"]
mod upstream;

const PLAN: &str = "../../docs/research/finite-plan.json";
const INPUTS: &str = "../../docs/research/finite-inputs.json";
const DECISION: &[u8] = include_bytes!("../../../docs/research/finite-063.json");

fn invoke(args: &[&str], success: bool) -> String {
    let run = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
        .args(args)
        .arg("--json")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    let err = String::from_utf8(run.stderr).unwrap();
    assert_eq!(
        run.status.code(),
        Some(if success { 0 } else { 1 }),
        "{err}"
    );
    if success {
        String::from_utf8(run.stdout).unwrap()
    } else {
        assert!(run.stdout.is_empty() && !err.contains("panicked"), "{err}");
        err
    }
}

#[test]
fn frozen_study_requires_one_price_and_both_term_loads() {
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("priced.json");
    let file = report.to_str().unwrap();
    let receipt = invoke(
        &[
            "finite-prices",
            "--plan",
            PLAN,
            "--inputs",
            INPUTS,
            "--out",
            file,
        ],
        true,
    );
    let receipt: Value = serde_json::from_str(&receipt).unwrap();
    let note: DesignNote = serde_json::from_slice(DECISION).unwrap();
    let data = fs::read(file).unwrap();
    note.check_inputs(
        include_bytes!("../../../docs/research/finite-plan.json"),
        &data,
    )
    .unwrap();
    assert_eq!(receipt["sha256"], note.evidence_sha256);
    let out: Value = serde_json::from_slice(&data).unwrap();
    for name in [
        "qualification_evidence",
        "hardware_verified",
        "representative",
        "deployment_authorized",
    ] {
        assert_eq!(out[name], false);
    }
    assert_eq!(out["control"]["joint_ideal"], json!([19]));
    assert_eq!(out["summary"]["coordinates"], 19200);
    assert_eq!(out["rank"]["totals"]["meter"]["oracle_matches"], 4056);
    assert_eq!(out["rank"]["totals"]["meter"]["mismatches"], 0);
    let diagnostics = out["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 60);
    assert!(
        diagnostics
            .iter()
            .all(|r| r["necessary_shared_gbps"].as_u64().unwrap() >= 122)
    );
    for (cal, n) in [(0, 10), (1, 2)] {
        let fits = diagnostics
            .iter()
            .filter(|d| d["calibrations_at_max_provision"][cal]["first_failure"].is_null())
            .count();
        assert_eq!(fits, n);
    }
    for band in out["summary"]["prices"].as_array().unwrap() {
        assert_eq!(band["shared"]["cold_designs"], 0);
        assert_eq!(band["dedicated"]["cold_designs"], 2);
        assert_eq!(band["dedicated"]["probe_designs"], json!([]));
        assert_eq!(band["coalesced_shared"]["probe_designs"], json!([]));
        let count = band["coalesced_dedicated"]["probe_designs"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(
            count,
            if band["gbps"].as_u64().unwrap() >= 40 {
                2
            } else {
                0
            }
        );
    }
    let best = &out["summary"]["prices"][6]["dedicated"];
    assert_eq!(
        best["frontier"],
        json!([[179, 2, 11, 24392], [179, 3, 8, 24392], [179, 6, 4, 24392]])
    );
    upstream::replay(file);
}

#[test]
fn rehashed_capsule_does_not_buy_an_unobserved_faster_reply() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("forged.json");
    let grid = dir.path().join("forged-plan.json");
    let mut plan: Value =
        serde_json::from_slice(include_bytes!("../../../docs/research/finite-plan.json")).unwrap();
    let mut input: Value =
        serde_json::from_slice(include_bytes!("../../../docs/research/finite-inputs.json"))
            .unwrap();
    let run = |source: &Value| {
        let bytes = serde_json::to_vec(source).unwrap();
        fs::write(&file, &bytes).unwrap();
        let mut updated = plan.clone();
        updated["inputs_sha256"] = json!(sha256_hex(&bytes));
        fs::write(&grid, serde_json::to_vec(&updated).unwrap()).unwrap();
        invoke(
            &[
                "finite-prices",
                "--plan",
                grid.to_str().unwrap(),
                "--inputs",
                file.to_str().unwrap(),
            ],
            false,
        )
    };
    input["windows"][7]["steps"][0]["response"] = json!(590);
    assert!(run(&input).contains("not the frozen"));
    input["windows"][7]["steps"][0]["withheld"] = json!(0);
    assert!(run(&input).contains("charge"));
    plan["qualification_evidence"] = json!(true);
    fs::write(&grid, serde_json::to_vec(&plan).unwrap()).unwrap();
    assert!(
        invoke(
            &[
                "finite-prices",
                "--plan",
                grid.to_str().unwrap(),
                "--inputs",
                INPUTS
            ],
            false
        )
        .contains("wrong finite plan")
    );
}

#[test]
fn verify_distinguishes_tampering_rehashing_and_incomplete_physical_replay() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("result.json");
    let plan = dir.path().join("grid.json");
    let mut p: Value =
        serde_json::from_slice(include_bytes!("../../../docs/research/finite-plan.json")).unwrap();
    p["max_owners_per_2pb"] = json!(1);
    p["lanes"] = json!([1]);
    p["links_gbps"] = json!([10]);
    p["max_capacity_pct"] = json!(100);
    fs::write(&plan, serde_json::to_vec(&p).unwrap()).unwrap();
    let plan = plan.to_str().unwrap();
    let file = file.to_str().unwrap();
    let produce = [
        "finite-prices",
        "--plan",
        plan,
        "--inputs",
        INPUTS,
        "--out",
        file,
    ];
    invoke(&produce, true);
    let orig = fs::read(file).unwrap();
    let pin = sha256_hex(&orig);
    let replay = |digest: &str, extra: &[&str], ok| {
        let mut args = vec![
            "verify-prices",
            "--plan",
            plan,
            "--inputs",
            INPUTS,
            "--report",
            file,
            "--sha256",
            digest,
        ];
        args.extend_from_slice(extra);
        invoke(&args, ok)
    };
    let verified: Value = serde_json::from_str(&replay(&pin, &[], true)).unwrap();
    assert_eq!(verified["verified"], true);
    assert_eq!(verified["physical_replay"], false);
    assert!(replay(&pin, &["--wave", "irrelevant"], false).contains("--file"));
    invoke(&produce, false);
    assert_eq!(fs::read(file).unwrap(), orig);
    let mut bad: Value = serde_json::from_slice(&orig).unwrap();
    bad["clocks"][0]["links"][0]["recorded"]["ceiling_ns"] = json!(32000);
    let forged = serde_json::to_vec(&bad).unwrap();
    fs::write(file, &forged).unwrap();
    assert!(replay(&pin, &[], false).contains("digest changed"));
    assert!(replay(&sha256_hex(&forged), &[], false).contains("does not reproduce"));
}
