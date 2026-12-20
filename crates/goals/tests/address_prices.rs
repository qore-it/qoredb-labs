use qoredb_goals::canonical::{digest_of, sha256_hex};
use qoredb_goals::convergence::{address, causal, layout};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

#[path = "address_prices/eval.rs"]
mod eval;
#[path = "address_prices/model.rs"]
mod model;
#[path = "address_prices/recompute.rs"]
mod recompute;

const PLAN_PATH: &str = "../../docs/research/address-plan.json";
const OWNER_PATH: &str = "tests/fixtures/owner-066.receipt.json";
const LAYOUT_PATH: &str = "tests/fixtures/layout-069.receipt.json";
const LIFECYCLE_PATH: &str = "tests/fixtures/lifecycle-070.receipt.json";
const NATIVE_PATH: &str = "tests/fixtures/native-071.receipt.json";
const CAUSAL_PATH: &str = "tests/fixtures/causal-072.receipt.json";
const PLAN_BYTES: &[u8] = include_bytes!("../../../docs/research/address-plan.json");
const PROTOCOL_BYTES: &[u8] = include_bytes!("../../../docs/research/address-protocol.md");
const SOURCES_BYTES: &[u8] = include_bytes!("../../../docs/research/address-sources.md");
const CAUSAL_NOTE_BYTES: &[u8] = include_bytes!("../../../docs/research/causal-072.json");
const OWNER_BYTES: &[u8] = include_bytes!("fixtures/owner-066.receipt.json");
const LAYOUT_BYTES: &[u8] = include_bytes!("fixtures/layout-069.receipt.json");
const LIFECYCLE_BYTES: &[u8] = include_bytes!("fixtures/lifecycle-070.receipt.json");
const NATIVE_BYTES: &[u8] = include_bytes!("fixtures/native-071.receipt.json");
const CAUSAL_BYTES: &[u8] = include_bytes!("fixtures/causal-072.receipt.json");
const LAYOUT_SPACE_SHA: &str = "343fbe2b8ac3024e39d810d72e974d320c15d5eea1f17c24e0be6ae979310eb6";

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

fn address_args<'a>(plan: &'a str, paths: &[&'a str; 7]) -> Vec<&'a str> {
    let flags = [
        "--prices",
        "--upstream",
        "--owner",
        "--layout",
        "--lifecycle",
        "--native",
        "--causal",
    ];
    let mut args = vec!["address-space", "--plan", plan];
    for (flag, path) in flags.into_iter().zip(paths) {
        args.extend_from_slice(&[flag, path]);
    }
    args
}

fn bump(v: &mut Value) -> bool {
    match v {
        Value::Bool(b) => {
            *b = !*b;
            true
        }
        Value::Number(n) => {
            if let Some(v) = n.as_u64() {
                *n = serde_json::Number::from(v + 1);
                true
            } else {
                false
            }
        }
        Value::String(s) => {
            s.push('x');
            true
        }
        Value::Array(a) => a.iter_mut().any(bump),
        Value::Object(m) => m.values_mut().any(bump),
        Value::Null => false,
    }
}

fn altered(bytes: &[u8]) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(bytes).unwrap();
    assert!(bump(&mut value));
    serde_json::to_vec(&value).unwrap()
}

fn expect_reject(args: &[&str], label: &str) {
    let err = invoke(args, false).to_ascii_lowercase();
    assert!(
        err.contains("digest")
            || err.contains("changed")
            || err.contains("flag")
            || err.contains("required")
            || err.contains("missing")
            || err.contains("invalid")
            || err.contains("unexpected"),
        "{label}: {err}"
    );
}

#[test]
fn address_price_space_recomputes_and_rejects_altered_sources() {
    let dir = tempfile::tempdir().unwrap();
    let priced_path = dir.path().join("priced.json");
    let upstream_path = dir.path().join("upstream.json");
    let priced_arg = priced_path.to_str().unwrap();
    let upstream_arg = upstream_path.to_str().unwrap();
    invoke(
        &[
            "finite-prices",
            "--plan",
            "../../docs/research/finite-plan.json",
            "--inputs",
            "../../docs/research/finite-inputs.json",
            "--out",
            priced_arg,
        ],
        true,
    );
    invoke(
        &[
            "upstream-study",
            "--plan",
            "../../docs/research/upstream-plan.json",
            "--prices",
            priced_arg,
            "--out",
            upstream_arg,
        ],
        true,
    );
    let priced = fs::read(&priced_path).unwrap();
    let upstream = fs::read(&upstream_path).unwrap();

    let plan: Value = serde_json::from_slice(PLAN_BYTES).unwrap();
    let causal_note: Value = serde_json::from_slice(CAUSAL_NOTE_BYTES).unwrap();
    assert_eq!(plan["schema"], "qoredb-goals/address-plan/v1");
    assert_eq!(plan["task"], causal_note["task"]);
    assert_eq!(plan["protocol_sha256"], json!(sha256_hex(PROTOCOL_BYTES)));
    assert_eq!(plan["sources_sha256"], json!(sha256_hex(SOURCES_BYTES)));
    assert_eq!(plan["prices_sha256"], json!(sha256_hex(&priced)));
    assert_eq!(plan["upstream_sha256"], json!(sha256_hex(&upstream)));
    assert_eq!(plan["owner_receipt_sha256"], json!(sha256_hex(OWNER_BYTES)));
    assert_eq!(
        plan["layout_receipt_sha256"],
        json!(sha256_hex(LAYOUT_BYTES))
    );
    assert_eq!(
        plan["lifecycle_receipt_sha256"],
        json!(sha256_hex(LIFECYCLE_BYTES))
    );
    assert_eq!(
        plan["native_receipt_sha256"],
        json!(sha256_hex(NATIVE_BYTES))
    );
    assert_eq!(
        plan["causal_receipt_sha256"],
        json!(sha256_hex(CAUSAL_BYTES))
    );
    assert_eq!(
        plan["causal_receipt_sha256"],
        causal_note["evidence_sha256"]
    );
    for (key, want) in [
        ("width", json!(8)),
        ("members", json!(3)),
        ("contexts", json!(4)),
        ("windows", json!(3)),
        ("repetitions", json!(4)),
        ("view_bytes", json!(1_024)),
        ("point_bytes", json!(2_048)),
        ("edit_bytes", json!(1_024)),
        ("passes", json!(3)),
        ("stride", json!(48)),
        ("edits", json!(32)),
        ("qualification_evidence", json!(false)),
    ] {
        assert_eq!(plan[key], want, "plan field {key}");
    }

    let causal_receipt: Value = serde_json::from_slice(CAUSAL_BYTES).unwrap();
    assert_eq!(causal_receipt["schema"], "qoredb-goals/verify-causal/v1");
    assert_eq!(causal_receipt["verified"], json!(true));
    assert_eq!(
        causal_receipt["plan_sha256"],
        json!(sha256_hex(causal::PLAN))
    );
    assert_eq!(causal_receipt["space_sha256"], plan["causal_space_sha256"]);
    assert_eq!(
        causal_receipt["native_receipt_sha256"],
        plan["native_receipt_sha256"]
    );
    assert_eq!(causal_receipt["physical"]["history_stores"], json!(3_072));
    assert_eq!(causal_receipt["physical"]["votes"], json!(1_152));
    assert_eq!(causal_receipt["summary"]["windows"], json!(576));
    for key in [
        "hardware_verified",
        "deployment_authorized",
        "representative",
        "qualification_evidence",
    ] {
        assert_eq!(causal_receipt[key], json!(false), "causal flag {key}");
    }

    let layout_report = layout::space(&priced, &upstream, OWNER_BYTES).unwrap();
    assert_eq!(layout_report["schema"], "qoredb-goals/layout-space/v1");
    assert_eq!(digest_of(&layout_report).unwrap(), LAYOUT_SPACE_SHA);

    let prior = causal::space([
        &priced[..],
        &upstream[..],
        OWNER_BYTES,
        LAYOUT_BYTES,
        LIFECYCLE_BYTES,
        NATIVE_BYTES,
    ])
    .unwrap();
    assert_eq!(
        digest_of(&prior).unwrap(),
        plan["causal_space_sha256"].as_str().unwrap()
    );
    assert_eq!(prior["summary"]["admitted"], json!(true));
    let mut cold_fits = BTreeMap::new();
    for link in prior["prices"]["cold"]["links"].as_array().unwrap() {
        let g = link["g"].as_u64().unwrap();
        cold_fits.insert(g, link["fits"].as_bool().unwrap());
    }
    assert_eq!(cold_fits.get(&50), Some(&false));
    assert_eq!(cold_fits.get(&100), Some(&true));

    let inputs: [&[u8]; 7] = [
        &priced[..],
        &upstream[..],
        OWNER_BYTES,
        LAYOUT_BYTES,
        LIFECYCLE_BYTES,
        NATIVE_BYTES,
        CAUSAL_BYTES,
    ];
    let report = address::space(inputs).unwrap();
    let stats = recompute::validate(&report, &layout_report, &cold_fits).unwrap();
    assert_eq!(report["plan_sha256"], json!(sha256_hex(PLAN_BYTES)));
    assert_eq!(report["causal_space_sha256"], plan["causal_space_sha256"]);
    assert_eq!(
        report["causal_receipt_sha256"],
        plan["causal_receipt_sha256"]
    );
    assert_eq!(report["handoff"], prior["summary"]);
    assert_eq!(report["cold"], prior["prices"]["cold"]["report"]);
    for key in [
        "hardware_verified",
        "representative",
        "deployment_authorized",
        "qualification_evidence",
    ] {
        assert_eq!(report[key], json!(false), "address flag {key}");
    }

    let paths = [
        priced_arg,
        upstream_arg,
        OWNER_PATH,
        LAYOUT_PATH,
        LIFECYCLE_PATH,
        NATIVE_PATH,
        CAUSAL_PATH,
    ];
    let cli_args = address_args(PLAN_PATH, &paths);
    let cli_report: Value = serde_json::from_str(&invoke(&cli_args, true)).unwrap();
    assert_eq!(cli_report, report);

    let mut rejected = 0usize;
    for i in 0..7 {
        let bad = altered(inputs[i]);
        let mut changed = inputs;
        changed[i] = bad.as_slice();
        assert!(
            address::space(changed).is_err(),
            "library accepted input {i}"
        );
        rejected += 1;
    }
    let bad_paths: Vec<String> = (0..7)
        .map(|i| {
            let path = dir.path().join(format!("bad-{i}.json"));
            fs::write(&path, altered(inputs[i])).unwrap();
            path.to_str().unwrap().to_string()
        })
        .collect();
    for i in 0..7 {
        let mut paths_i = paths;
        paths_i[i] = &bad_paths[i];
        expect_reject(&address_args(PLAN_PATH, &paths_i), "altered input");
        rejected += 1;
    }
    for (label, mutate) in [
        ("plan flag", 0usize),
        ("protocol pin", 1usize),
        ("sources pin", 2usize),
        ("space pin", 3usize),
    ] {
        let mut bad_plan = plan.clone();
        match mutate {
            0 => bad_plan["qualification_evidence"] = json!(true),
            1 => bad_plan["protocol_sha256"] = json!("0".repeat(64)),
            2 => bad_plan["sources_sha256"] = json!("1".repeat(64)),
            _ => bad_plan["causal_space_sha256"] = json!("2".repeat(64)),
        }
        let path = dir.path().join(format!("bad-plan-{mutate}.json"));
        fs::write(&path, serde_json::to_vec(&bad_plan).unwrap()).unwrap();
        expect_reject(&address_args(path.to_str().unwrap(), &paths), label);
        rejected += 1;
    }
    let mut missing = address_args(PLAN_PATH, &paths);
    missing.truncate(missing.len() - 2);
    expect_reject(&missing, "missing causal");
    rejected += 1;
    let mut unknown = address_args(PLAN_PATH, &paths);
    unknown.extend_from_slice(&["--wave", "irrelevant"]);
    expect_reject(&unknown, "unknown flag");
    rejected += 1;

    eprintln!(
        "address_prices groups={} thresholds={} nulls={} joint_total={} cpu_bound={} admitted={} rejected={}",
        stats.groups,
        stats.thresholds,
        stats.nulls,
        stats.joint_total,
        stats.cpu_bound,
        stats.admitted,
        rejected
    );
    assert!(stats.admitted);
}
