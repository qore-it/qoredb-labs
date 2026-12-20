use super::*;
use std::path::Path;

mod handoff;
mod handoff_expected;
mod handoff_witness;
mod mutations;
mod prices;
mod prices_cold;
mod prices_model;
mod prices_report;

const PLAN: &str = "../../docs/research/causal-plan.json";
const OWNER: &str = "tests/fixtures/owner-066.receipt.json";
const LAYOUT: &str = "tests/fixtures/layout-069.receipt.json";
const LIFECYCLE: &str = "tests/fixtures/lifecycle-070.receipt.json";
const NATIVE: &str = "tests/fixtures/native-071.receipt.json";
const PLAN_BYTES: &[u8] = include_bytes!("../../../../docs/research/causal-plan.json");
const PROTOCOL_BYTES: &[u8] = include_bytes!("../../../../docs/research/causal-protocol.md");
const NATIVE_PLAN_BYTES: &[u8] = include_bytes!("../../../../docs/research/native-plan.json");
const OWNER_BYTES: &[u8] = include_bytes!("../fixtures/owner-066.receipt.json");
const LAYOUT_BYTES: &[u8] = include_bytes!("../fixtures/layout-069.receipt.json");
const LIFECYCLE_BYTES: &[u8] = include_bytes!("../fixtures/lifecycle-070.receipt.json");
const NATIVE_BYTES: &[u8] = include_bytes!("../fixtures/native-071.receipt.json");

fn causal_args<'a>(paths: [&'a str; 7], out: Option<&'a str>) -> Vec<&'a str> {
    let [plan, prices, routes, owner, layout, lifecycle, native] = paths;
    let mut args = vec![
        "causal-space",
        "--plan",
        plan,
        "--prices",
        prices,
        "--upstream",
        routes,
        "--owner",
        owner,
        "--layout",
        layout,
        "--lifecycle",
        lifecycle,
        "--native",
        native,
    ];
    if let Some(path) = out {
        args.extend_from_slice(&["--out", path]);
    }
    args
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn validate_report(
    report: &Value,
    expected_prices: &prices::Expected,
    plan: &Value,
) -> Result<usize, String> {
    let mut checks = 0usize;
    macro_rules! ck {
        ($cond:expr, $($msg:tt)*) => {{
            checks += 1;
            if !($cond) { return Err(format!($($msg)*)); }
        }};
    }
    ck!(
        report["schema"] == "qoredb-goals/causal-space/v1",
        "causal space schema"
    );
    ck!(
        report["plan_sha256"] == sha256_hex(PLAN_BYTES),
        "causal plan pin"
    );
    ck!(
        report["native_space_sha256"] == plan["native_space_sha256"],
        "native space pin"
    );
    ck!(
        report["native_receipt_sha256"] == plan["native_receipt_sha256"],
        "native receipt pin"
    );
    for key in [
        "representative",
        "hardware_verified",
        "deployment_authorized",
        "qualification_evidence",
    ] {
        ck!(report[key] == json!(false), "causal evidence flag {key}");
    }
    let handoff_checks = handoff::validate(&report["handoff"])?;
    checks += handoff_checks;
    let price_checks = prices::validate(&report["prices"], expected_prices)?;
    checks += price_checks;
    let summary = report.get("summary").ok_or("missing causal summary")?;
    ck!(
        summary.get("schedules") == report["handoff"].get("schedules"),
        "summary schedules"
    );
    ck!(
        summary.get("forced") == report["handoff"].get("forced"),
        "summary forced"
    );
    ck!(
        summary.get("boundaries") == report["prices"].get("boundaries"),
        "summary boundaries"
    );
    let admitted = report["handoff"]["admitted"].as_bool() == Some(true)
        && report["prices"]["admitted"].as_bool() == Some(true);
    ck!(
        summary.get("admitted").and_then(Value::as_bool) == Some(admitted),
        "summary admitted"
    );
    Ok(checks)
}

pub(super) fn replay(prices_arg: &str, routes_arg: &str, q: &Value) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("causal.json");
    let out_arg = out.to_str().unwrap();
    let args = causal_args(
        [
            PLAN, prices_arg, routes_arg, OWNER, LAYOUT, LIFECYCLE, NATIVE,
        ],
        Some(out_arg),
    );
    let receipt: Value = serde_json::from_str(&invoke(&args, true)).unwrap();
    let bytes = fs::read(&out).unwrap();
    assert!(bytes.len() <= 4 << 20, "causal report exceeds 4 MiB");
    let report: Value = serde_json::from_slice(&bytes).unwrap();
    let report_sha = sha256_hex(&bytes);
    assert_eq!(receipt["schema"], "qoredb-goals/causal-space/v1");
    assert_eq!(receipt["sha256"], report_sha);
    assert_eq!(receipt["plan_sha256"], sha256_hex(PLAN_BYTES));
    assert_eq!(receipt["verified"], false);
    assert_eq!(receipt["qualification_evidence"], false);
    assert_eq!(receipt["summary"], report["summary"]);

    let plan: Value = serde_json::from_slice(PLAN_BYTES).unwrap();
    let prices_bytes = fs::read(prices_arg).unwrap();
    let routes_bytes = fs::read(routes_arg).unwrap();
    assert_eq!(
        plan["schema"], "qoredb-goals/causal-plan/v1",
        "causal plan schema"
    );
    assert_eq!(plan["protocol_sha256"], sha256_hex(PROTOCOL_BYTES));
    assert_eq!(plan["prices_sha256"], sha256_hex(&prices_bytes));
    assert_eq!(plan["upstream_sha256"], sha256_hex(&routes_bytes));
    assert_eq!(plan["owner_receipt_sha256"], sha256_hex(OWNER_BYTES));
    assert_eq!(plan["layout_receipt_sha256"], sha256_hex(LAYOUT_BYTES));
    assert_eq!(
        plan["lifecycle_receipt_sha256"],
        sha256_hex(LIFECYCLE_BYTES)
    );
    assert_eq!(plan["native_receipt_sha256"], sha256_hex(NATIVE_BYTES));
    assert_eq!(
        (
            plan["width"].as_u64(),
            plan["windows"].as_u64(),
            plan["repetitions"].as_u64(),
            plan["members"].as_u64(),
            plan["contexts"].as_u64(),
            plan["transfer_bytes"].as_u64(),
            plan["transfer_passes"].as_u64(),
            plan["order_bps"].as_u64(),
            plan["seal_period"].as_u64()
        ),
        (
            Some(8),
            Some(3),
            Some(8),
            Some(3),
            Some(4),
            Some(31_232),
            Some(61_440),
            Some(1_083_273_391),
            Some(3)
        )
    );
    assert_eq!(plan["qualification_evidence"], false);

    let native: Value = serde_json::from_slice(NATIVE_BYTES).unwrap();
    assert_eq!(native["schema"], "qoredb-goals/verify-native/v1");
    assert_eq!(native["verified"], true);
    assert_eq!(native["plan_sha256"], sha256_hex(NATIVE_PLAN_BYTES));
    assert_eq!(native["space_sha256"], plan["native_space_sha256"]);
    assert_eq!(native["receipt_sha256"], plan["lifecycle_receipt_sha256"]);
    assert_eq!(native["summary"]["ranked_probes"], 55040);
    assert_eq!(native["summary"]["files"], 20);
    for key in [
        "hardware_verified",
        "representative",
        "deployment_authorized",
        "qualification_evidence",
    ] {
        assert_eq!(native[key], false, "native control flag {key}");
    }
    assert_eq!(
        sha256_hex(&serde_json::to_vec(q).unwrap()),
        "343fbe2b8ac3024e39d810d72e974d320c15d5eea1f17c24e0be6ae979310eb6"
    );

    let cold_fits = prices_cold::cold_link_fits(&report["prices"]["cold"])
        .unwrap_or_else(|e| panic!("cold link fits: {e}"));
    let expected_prices =
        prices::build(q, &cold_fits).expect("independent D072 price reconstruction");
    let checks = validate_report(&report, &expected_prices, &plan).unwrap_or_else(|e| {
        panic!("causal report validation failed: {e}");
    });
    let (mutations, cli_rejected) =
        mutations::run(prices_arg, routes_arg, &report, &expected_prices, &plan);
    let handoff = &report["handoff"];
    eprintln!(
        "causal_checks cases={} schedules={} projections={} forced={} groups={} paired_prices={} thresholds={} arithmetic_checks={} checks={} mutations_rejected={} cli_rejected={} admitted={} report_sha256={}",
        handoff["cases"],
        handoff["schedules"].as_array().map(Vec::len).unwrap_or(0),
        handoff["projections"].as_array().map(Vec::len).unwrap_or(0),
        handoff["forced"],
        expected_prices.groups.len(),
        expected_prices.paired,
        expected_prices.thresholds,
        expected_prices.arithmetic_checks,
        checks,
        mutations,
        cli_rejected,
        report["summary"]["admitted"],
        report_sha,
    );
    let _ = &dir;
}
