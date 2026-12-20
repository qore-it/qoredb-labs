use super::*;

#[path = "mutations.rs"]
mod mutations;
#[path = "pricing.rs"]
mod pricing;
#[path = "pricing_input.rs"]
mod pricing_input;
#[path = "programs.rs"]
mod programs;
#[path = "schema.rs"]
mod schema;
#[path = "synthesis.rs"]
mod synthesis;

const PLAN: &str = "../../docs/research/native-plan.json";
const OWNER: &str = "tests/fixtures/owner-066.receipt.json";
const LAYOUT: &str = "tests/fixtures/layout-069.receipt.json";
const LIFECYCLE: &str = "tests/fixtures/lifecycle-070.receipt.json";
const PLAN_BYTES: &[u8] = include_bytes!("../../../../docs/research/native-plan.json");
const OWNER_BYTES: &[u8] = include_bytes!("../fixtures/owner-066.receipt.json");
const LAYOUT_BYTES: &[u8] = include_bytes!("../fixtures/layout-069.receipt.json");
const LIFECYCLE_BYTES: &[u8] = include_bytes!("../fixtures/lifecycle-070.receipt.json");
const LAYOUT_SPACE_SHA256: &str =
    "343fbe2b8ac3024e39d810d72e974d320c15d5eea1f17c24e0be6ae979310eb6";
const LIFECYCLE_SPACE_SHA256: &str =
    "0d3543e8692fab8334920068e49cd3c8785182dbbd0f933c24671d1c81a45fe0";

fn native_args<'a>(
    plan: &'a str,
    prices: &'a str,
    routes: &'a str,
    owner: &'a str,
    layout: &'a str,
    lifecycle: &'a str,
    out: Option<&'a str>,
) -> Vec<&'a str> {
    let mut args = vec![
        "native-space",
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
    ];
    if let Some(path) = out {
        args.extend_from_slice(&["--out", path]);
    }
    args
}

struct Expected {
    plan_sha: String,
    receipt_sha: String,
    source_sha: String,
    inventory_sha: String,
    lifecycle_space_sha: String,
    q_sha: String,
    observed: Value,
    prices: pricing::Expected,
    synthesis: synthesis::Expected,
}

fn validate_report(report: &Value, exp: &Expected) -> Result<usize, String> {
    let mut checks = 0usize;
    macro_rules! ck {
        ($cond:expr, $($msg:tt)*) => {{
            checks += 1;
            if !($cond) { return Err(format!($($msg)*)); }
        }};
    }
    ck!(
        report.get("schema").and_then(Value::as_str) == Some("qoredb-goals/native-space/v1"),
        "native space schema"
    );
    ck!(
        report.get("plan_sha256").and_then(Value::as_str) == Some(exp.plan_sha.as_str()),
        "native plan pin"
    );
    ck!(
        report.get("receipt_sha256").and_then(Value::as_str) == Some(exp.receipt_sha.as_str()),
        "native lifecycle receipt pin"
    );
    ck!(
        report.get("source_sha256").and_then(Value::as_str) == Some(exp.source_sha.as_str()),
        "native source pin"
    );
    ck!(
        report.get("inventory_sha256").and_then(Value::as_str) == Some(exp.inventory_sha.as_str()),
        "native inventory pin"
    );
    for key in [
        "hardware_verified",
        "representative",
        "deployment_authorized",
        "qualification_evidence",
    ] {
        ck!(
            report.get(key).and_then(Value::as_bool) == Some(false),
            "native evidence flag {key}"
        );
    }
    ck!(
        report.get("observed") == Some(&exp.observed),
        "native observed growth"
    );
    let controls = report.get("controls").ok_or("missing native controls")?;
    ck!(controls["cells"] == 2304, "control cells");
    ck!(
        controls["groups"].as_array().is_some_and(|g| g.len() == 8),
        "control groups"
    );
    ck!(
        controls["scalar_admitted"] == true,
        "control scalar_admitted"
    );
    ck!(controls["combined_positions"] == 8, "control positions");
    ck!(
        controls["second_full_over_pending"] == false,
        "control pending"
    );
    ck!(
        controls["vote_ns"] == json!(pricing::VOTE_NS),
        "control vote_ns"
    );
    ck!(
        controls["local_ns"] == json!(pricing::LOCAL_NS),
        "control local_ns"
    );
    let prices = report.get("prices").ok_or("missing native prices")?;
    checks += schema::validate_prices(prices, &exp.prices, &exp.q_sha, &exp.lifecycle_space_sha)?;
    let synth = report.get("synthesis").ok_or("missing synthesis")?;
    checks += synthesis::validate(synth, &exp.synthesis)?;
    let summary = report.get("summary").ok_or("missing native summary")?;
    let want_summary = json!({
        "programs": exp.synthesis.programs.len(),
        "safe": exp.synthesis.safe,
        "release_worlds": exp.synthesis.worlds,
        "guard_mask": exp.synthesis.mask,
        "admitted": exp.prices.admitted,
        "boundaries": schema::expected_boundaries(&exp.prices.boundaries),
        "qualification_evidence": false,
    });
    ck!(summary == &want_summary, "native summary");
    Ok(checks)
}

pub(super) fn replay(prices: &str, routes: &str, q: &Value) {
    let directory = tempfile::tempdir().unwrap();
    let report_path = directory.path().join("native.json");
    let report_arg = report_path.to_str().unwrap();
    let args = native_args(
        PLAN,
        prices,
        routes,
        OWNER,
        LAYOUT,
        LIFECYCLE,
        Some(report_arg),
    );
    let receipt: Value = serde_json::from_str(&invoke(&args, true)).unwrap();
    let bytes = fs::read(&report_path).unwrap();
    assert!(bytes.len() <= 4 << 20);
    let report: Value = serde_json::from_slice(&bytes).unwrap();
    let report_sha = sha256_hex(&bytes);
    let plan_sha = sha256_hex(PLAN_BYTES);
    let receipt_sha = sha256_hex(LIFECYCLE_BYTES);
    assert_eq!(receipt["schema"], "qoredb-goals/native-space/v1");
    assert_eq!(receipt["sha256"], report_sha);
    assert_eq!(receipt["plan_sha256"], plan_sha);
    assert_eq!(receipt["verified"], false);
    assert_eq!(receipt["qualification_evidence"], false);
    assert_eq!(receipt["summary"], report["summary"]);

    let lifecycle: Value = serde_json::from_slice(LIFECYCLE_BYTES).unwrap();
    assert_eq!(lifecycle["schema"], "qoredb-goals/verify-lifecycle/v2");
    assert_eq!(lifecycle["verified"], true);
    assert_eq!(lifecycle["space_sha256"], LIFECYCLE_SPACE_SHA256);
    let q_sha = sha256_hex(&serde_json::to_vec(q).unwrap());
    assert_eq!(q_sha, LAYOUT_SPACE_SHA256);
    let expected = Expected {
        plan_sha,
        receipt_sha,
        source_sha: lifecycle["report_sha256"].as_str().unwrap().into(),
        inventory_sha: lifecycle["physical"]["inventory_sha256"]
            .as_str()
            .unwrap()
            .into(),
        lifecycle_space_sha: lifecycle["space_sha256"].as_str().unwrap().into(),
        q_sha,
        observed: lifecycle["summary"]["growth"].clone(),
        prices: pricing::build(q).expect("independent D069/D071 price reconstruction"),
        synthesis: synthesis::build().expect("independent native synthesis reconstruction"),
    };
    let checks = validate_report(&report, &expected).expect("native report validation");

    let (mutations, cli_rejected) = mutations::run(prices, routes, &report, &expected);
    eprintln!(
        "native_checks rows={} cells={} thresholds={} arithmetic_checks={} groups={} programs={} worlds={} mask={} table={} minimality_masks={} checks={} mutations_rejected={} cli_rejected={} report_sha256={}",
        expected.prices.base_rows,
        expected.prices.base_cells,
        expected.prices.thresholds,
        expected.prices.arithmetic_checks,
        expected.prices.groups.len(),
        expected.synthesis.programs.len(),
        expected.synthesis.worlds,
        expected.synthesis.mask,
        expected.synthesis.table.len(),
        expected.synthesis.minimality_checks,
        checks,
        mutations,
        cli_rejected,
        report_sha,
    );
}
