use super::*;
use std::path::Path;

#[path = "check.rs"]
mod check;
#[path = "model.rs"]
mod model;
#[path = "spec.rs"]
mod spec;

const PLAN: &str = "../../docs/research/lifecycle-plan.json";
const OWNER: &str = "tests/fixtures/owner-066.receipt.json";
const LAYOUT: &str = "tests/fixtures/layout-069.receipt.json";
const PLAN_BYTES: &[u8] = include_bytes!("../../../../docs/research/lifecycle-plan.json");
const LAYOUT_PLAN_BYTES: &[u8] = include_bytes!("../../../../docs/research/layout-plan.json");
const UPSTREAM_PLAN_BYTES: &[u8] = include_bytes!("../../../../docs/research/upstream-plan.json");
const PROTOCOL_BYTES: &[u8] = include_bytes!("../../../../docs/research/lifecycle-protocol.md");
const LAYOUT_NOTE_BYTES: &[u8] = include_bytes!("../../../../docs/research/layout-069.json");
const OWNER_BYTES: &[u8] = include_bytes!("../fixtures/owner-066.receipt.json");
const LAYOUT_BYTES: &[u8] = include_bytes!("../fixtures/layout-069.receipt.json");

fn lifecycle_args<'a>(
    plan: &'a str,
    prices: &'a str,
    upstream: &'a str,
    owner: &'a str,
    layout: &'a str,
    out: Option<&'a str>,
) -> Vec<&'a str> {
    let mut v = vec![
        "lifecycle-space",
        "--plan",
        plan,
        "--prices",
        prices,
        "--upstream",
        upstream,
        "--owner",
        owner,
        "--layout",
        layout,
    ];
    if let Some(out) = out {
        v.extend_from_slice(&["--out", out]);
    }
    v
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

pub(super) fn replay(prices_arg: &str, upstream_arg: &str, prior: &Value) {
    let prices = fs::read(prices_arg).unwrap();
    let upstream = fs::read(upstream_arg).unwrap();
    let prices_sha = sha256_hex(&prices);
    let upstream_sha = sha256_hex(&upstream);
    let owner_sha = sha256_hex(OWNER_BYTES);
    let layout_sha = sha256_hex(LAYOUT_BYTES);
    assert_eq!(
        prices_sha,
        "4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322"
    );
    assert_eq!(
        upstream_sha,
        "499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d"
    );
    assert_eq!(
        owner_sha,
        "0e4c19bd368004109cfc0061439ed6da2efe11ce8f110fea2c3a720a10628d70"
    );
    assert_eq!(
        layout_sha,
        "16d669fdc364a5fe0beb39a5458a2ac7bde4bb4e346c739a9e5ea9f098b4a52f"
    );
    let plan: Value = serde_json::from_slice(PLAN_BYTES).unwrap();
    let layout_note: Value = serde_json::from_slice(LAYOUT_NOTE_BYTES).unwrap();
    let upstream_plan: Value = serde_json::from_slice(UPSTREAM_PLAN_BYTES).unwrap();
    assert_eq!(plan["protocol_sha256"], sha256_hex(PROTOCOL_BYTES));
    assert_eq!(plan["task"], layout_note["task"]);
    assert_eq!(
        plan["layout_receipt_sha256"],
        layout_note["evidence_sha256"]
    );
    assert_eq!(plan["layout_receipt_sha256"], layout_sha);
    assert_eq!(upstream_plan["prices_sha256"], prices_sha);
    let plan_sha = sha256_hex(PLAN_BYTES);
    let layout_plan_sha = sha256_hex(LAYOUT_PLAN_BYTES);
    let upstream_plan_sha = sha256_hex(UPSTREAM_PLAN_BYTES);
    let layout_space_sha = plan["layout_space_sha256"].as_str().unwrap();

    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        sha256_hex(&serde_json::to_vec(prior).unwrap()),
        layout_space_sha
    );
    assert_eq!(prior["schema"], "qoredb-goals/layout-space/v1");

    let report_path = dir.path().join("d070-lifecycle.json");
    let report_arg = report_path.to_str().unwrap();
    let args = lifecycle_args(
        PLAN,
        prices_arg,
        upstream_arg,
        OWNER,
        LAYOUT,
        Some(report_arg),
    );
    let receipt: Value = serde_json::from_str(&invoke(&args, true)).unwrap();
    let report_bytes = fs::read(&report_path).unwrap();
    assert!(report_bytes.len() <= 4 << 20);
    let report_sha = sha256_hex(&report_bytes);
    assert_eq!(
        report_sha,
        "0d3543e8692fab8334920068e49cd3c8785182dbbd0f933c24671d1c81a45fe0"
    );
    assert_eq!(receipt["schema"], "qoredb-goals/lifecycle-space/v1");
    assert_eq!(receipt["sha256"], report_sha);
    assert_eq!(receipt["plan_sha256"], plan_sha);
    assert_eq!(receipt["verified"], false);
    assert_eq!(receipt["qualification_evidence"], false);
    let report: Value = serde_json::from_slice(&report_bytes).unwrap();
    assert_eq!(receipt["summary"], report["summary"]);
    let layout_receipt: Value = serde_json::from_slice(LAYOUT_BYTES).unwrap();
    let pins = spec::Pins {
        prices_sha: &prices_sha,
        upstream_sha: &upstream_sha,
        upstream_plan_sha: &upstream_plan_sha,
        owner_receipt_sha: &owner_sha,
        layout_receipt_sha: &layout_sha,
        layout_plan_sha: &layout_plan_sha,
        layout_space_sha,
    };
    let expected = model::Expected::build(
        &plan,
        &plan_sha,
        &pins,
        prior,
        &layout_receipt,
        &report["cold"],
    )
    .unwrap();
    let full = &expected.cold[0].rates;
    assert_eq!(
        (
            full.per,
            full.hot,
            full.stock,
            full.space,
            full.audit,
            full.repair,
            full.order,
            full.search
        ),
        (
            1_543_741_440,
            4_631_224_320,
            400_137_781_248_000,
            1_000_344_453_120_000,
            154_374_144,
            220_534_492,
            793_821_871,
            0
        )
    );
    let frontier = &expected.cold[1].rates;
    assert_eq!(
        (
            frontier.per,
            frontier.hot,
            frontier.stock,
            frontier.space,
            frontier.audit,
            frontier.repair,
            frontier.order,
            frontier.search
        ),
        (
            823_328_768,
            2_469_986_304,
            213_406_816_665_600,
            533_517_041_664_000,
            82_332_877,
            117_618_396,
            690_905_775,
            835_584_000
        )
    );
    let max_pct = upstream_plan["max_capacity_pct"].as_u64().unwrap();
    let checks = check::validate(&report, &expected, max_pct).unwrap();
    for (i, calendar) in report["cold"].as_array().unwrap().iter().enumerate() {
        for link in calendar["links"].as_array().unwrap() {
            for p in link["points"].as_array().unwrap() {
                assert_eq!(p["witness"]["pct"], if i == 1 { 296 } else { 300 });
                assert_eq!(p["first_pct"].as_u64(), (i == 1).then_some(297));
            }
        }
    }
    for g in report["summary"]["groups"].as_array().unwrap() {
        let admitted = g["projection"] == 81920 && g["g"] == 100;
        assert_eq!(g["joint"][0], json!([u8::from(admitted), 0, 0, 0]));
        assert_eq!(g["best_clock_ns"][0].as_u64(), admitted.then_some(1132));
        assert_eq!(g["equal_price_counts"], json!([0, 0, 0]));
    }
    assert!(checks > 10_000, "unexpectedly small check count: {checks}");
    let survivors = expected
        .summary
        .groups
        .iter()
        .map(|g| {
            format!(
                "{}:{}:{}:{:?}:{:?}",
                g.projection, g.g, g.pending, g.best_clock_ns, g.joint[0][0]
            )
        })
        .collect::<Vec<_>>();
    eprintln!(
        "lifecycle_prices independent checks={checks} scalar_admitted={} groups={survivors:?}",
        expected.summary.scalar_admitted
    );

    let mut mutations = 0usize;
    let mut reject_mutation = |label: &str, mutate: &dyn Fn(&mut Value)| {
        let mut copy = report.clone();
        mutate(&mut copy);
        let err = check::validate(&copy, &expected, max_pct)
            .expect_err(&format!("mutation {label} was accepted"));
        assert!(!err.is_empty(), "{label}");
        mutations += 1;
    };
    reject_mutation("wrong price", &|r| {
        r["cells"][0]["price"]["bytes_ns"] = json!(0);
    });
    reject_mutation("wrong price echo", &|r| {
        r["cells"][0]["price"]["check_ns"] = json!(1);
    });
    reject_mutation("wrong extra_ns", &|r| {
        r["cells"][0]["extra_ns"] = json!(0);
    });
    let boundary_idx = report["cells"]
        .as_array()
        .unwrap()
        .iter()
        .position(|c| c["limits"][0]["max_local_ns"].is_u64())
        .unwrap();
    reject_mutation("boundary max_local_ns", &|r| {
        let n = r["cells"][boundary_idx]["limits"][0]["max_local_ns"]
            .as_u64()
            .unwrap();
        r["cells"][boundary_idx]["limits"][0]["max_local_ns"] = json!(n + 1);
    });
    reject_mutation("boundary next_ns", &|r| {
        let n = expected.cells[boundary_idx].limits[0].next_ns;
        r["cells"][boundary_idx]["limits"][0]["next_ns"] = json!(n + 1);
    });
    reject_mutation("boundary fits", &|r| {
        r["cells"][0]["limits"][0]["fits"][0] = json!(!expected.cells[0].limits[0].fits[0]);
    });
    reject_mutation("boundary binding", &|r| {
        r["cells"][0]["limits"][0]["binding"] = json!("invented");
    });
    reject_mutation("boundary cpu_binding", &|r| {
        r["cells"][0]["limits"][0]["cpu_binding"] = json!(!expected.cells[0].limits[0].cpu_binding);
    });
    reject_mutation("calibration ledger", &|r| {
        r["calibration"]["ledger"] = json!(0);
    });
    reject_mutation("evidence flag", &|r| {
        r["qualification_evidence"] = json!(true);
    });
    reject_mutation("evidence layout pin", &|r| {
        r["layout_space_sha256"] = json!("0".repeat(64));
    });
    reject_mutation("cold growth rate", &|r| {
        r["cold"][0]["per"] = json!(0);
    });
    reject_mutation("cold no-retirement", &|r| {
        r["cold"][1]["no_retirement"]["within_16x_limit"] = json!(true);
    });
    reject_mutation("cold link verdict", &|r| {
        let old = r["cold"][0]["links"][0]["fits"].as_bool().unwrap();
        r["cold"][0]["links"][0]["fits"] = json!(!old);
    });
    reject_mutation("cold scenario verdict", &|r| {
        r["cold"][0]["links"][0]["points"][0]["witness"]["failed_scenarios"] = json!([]);
    });
    reject_mutation("cold observation consistency", &|r| {
        r["cold"][1]["links"][0]["points"][0]["first_fit"]["observations"][0]["space_fits"] =
            json!(false);
    });
    reject_mutation("summary joint", &|r| {
        let old = r["summary"]["groups"][0]["joint"][0][0].as_u64().unwrap();
        r["summary"]["groups"][0]["joint"][0][0] = json!(old + 1);
    });
    let best_group = report["summary"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .position(|g| g["best_clock_ns"][0].is_u64())
        .unwrap_or(0);
    reject_mutation("summary best clock", &|r| {
        let old = r["summary"]["groups"][best_group]["best_clock_ns"][0].as_u64();
        r["summary"]["groups"][best_group]["best_clock_ns"][0] = json!(old.map_or(0, |n| n + 1));
    });
    reject_mutation("summary scalar flag", &|r| {
        let old = r["summary"]["scalar_admitted"].as_bool().unwrap();
        r["summary"]["scalar_admitted"] = json!(!old);
    });
    reject_mutation("cell count", &|r| {
        r["cells"].as_array_mut().unwrap().pop();
    });

    let bad_prices_path = dir.path().join("bad-prices.json");
    let mut bad_prices: Value = serde_json::from_slice(&prices).unwrap();
    let old = bad_prices["diagnostics"][0]["necessary_shared_gbps"]
        .as_u64()
        .unwrap();
    bad_prices["diagnostics"][0]["necessary_shared_gbps"] = json!(old + 1);
    write_json(&bad_prices_path, &bad_prices);
    let bad_upstream_path = dir.path().join("bad-upstream.json");
    let mut bad_upstream: Value = serde_json::from_slice(&upstream).unwrap();
    let old = bad_upstream["summary"]["coordinates"].as_u64().unwrap();
    bad_upstream["summary"]["coordinates"] = json!(old + 1);
    write_json(&bad_upstream_path, &bad_upstream);
    let bad_owner_path = dir.path().join("bad-owner.json");
    let mut bad_owner: Value = serde_json::from_slice(OWNER_BYTES).unwrap();
    let old = bad_owner["live"][0]["windows"][0]["budget_ns"]
        .as_u64()
        .unwrap();
    bad_owner["live"][0]["windows"][0]["budget_ns"] = json!(old + 1);
    write_json(&bad_owner_path, &bad_owner);
    let bad_layout_path = dir.path().join("bad-layout.json");
    let mut bad_layout: Value = serde_json::from_slice(LAYOUT_BYTES).unwrap();
    let old = bad_layout["samples"][0]["ledger_growth"].as_u64().unwrap();
    bad_layout["samples"][0]["ledger_growth"] = json!(old + 1);
    write_json(&bad_layout_path, &bad_layout);
    let bad_plan_path = dir.path().join("bad-plan.json");
    let mut bad_plan: Value = plan.clone();
    bad_plan["projection_bytes"] = json!([81_920, 196_608]);
    write_json(&bad_plan_path, &bad_plan);
    let cases = [
        (
            "wrong price",
            PLAN,
            bad_prices_path.to_str().unwrap(),
            upstream_arg,
            OWNER,
            LAYOUT,
        ),
        (
            "wrong upstream",
            PLAN,
            prices_arg,
            bad_upstream_path.to_str().unwrap(),
            OWNER,
            LAYOUT,
        ),
        (
            "wrong owner evidence",
            PLAN,
            prices_arg,
            upstream_arg,
            bad_owner_path.to_str().unwrap(),
            LAYOUT,
        ),
        (
            "wrong layout evidence",
            PLAN,
            prices_arg,
            upstream_arg,
            OWNER,
            bad_layout_path.to_str().unwrap(),
        ),
        (
            "wrong plan evidence",
            bad_plan_path.to_str().unwrap(),
            prices_arg,
            upstream_arg,
            OWNER,
            LAYOUT,
        ),
    ];
    for (label, p, q, u, o, l) in cases {
        let args = lifecycle_args(p, q, u, o, l, None);
        let err = invoke(&args, false);
        assert!(
            err.contains("digest") || err.contains("changed") || err.contains("invalid"),
            "{label}: {err}"
        );
    }
    eprintln!(
        "lifecycle_prices mutations rejected={mutations} cli_inputs_rejected={} checks={checks}",
        cases.len()
    );
}
