use super::*;

fn expect_invalid(args: &[&str], label: &str) {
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

pub(super) fn run(
    prices_arg: &str,
    routes_arg: &str,
    report: &Value,
    expected_prices: &prices::Expected,
    plan: &Value,
) -> (usize, usize) {
    let dir = tempfile::tempdir().unwrap();
    let mut mutations = 0usize;
    let mut reject = |label: &str, mutate: &dyn Fn(&mut Value)| {
        let mut copy = report.clone();
        mutate(&mut copy);
        let err = validate_report(&copy, expected_prices, plan)
            .expect_err(&format!("mutation {label} was accepted"));
        assert!(!err.is_empty(), "{label}");
        mutations += 1;
    };
    reject("handoff fence count", &|r| {
        let old = r["handoff"]["schedules"][0]["fenced_by_cut"][0]
            .as_u64()
            .unwrap();
        r["handoff"]["schedules"][0]["fenced_by_cut"][0] = json!(old + 1);
    });
    reject("handoff matched majorities", &|r| {
        let old = r["handoff"]["schedules"][0]["matched_majorities"]
            .as_u64()
            .unwrap();
        r["handoff"]["schedules"][0]["matched_majorities"] = json!(old - 1);
    });
    reject("handoff unsafe schedule", &|r| {
        r["handoff"]["schedules"][1]["safe"] = json!(true);
    });
    reject("handoff failure witness", &|r| {
        let old = r["handoff"]["schedules"][1]["first_failure"]["debt"][0]
            .as_u64()
            .unwrap();
        r["handoff"]["schedules"][1]["first_failure"]["debt"][0] = json!(old + 1);
    });
    reject("handoff projection conflicts", &|r| {
        let old = r["handoff"]["projections"][0]["incompatible"]
            .as_u64()
            .unwrap();
        r["handoff"]["projections"][0]["incompatible"] = json!(old + 1);
    });
    reject("handoff projection witness", &|r| {
        let old = r["handoff"]["projections"][0]["first"]["right"]["case"]["candidate"]
            .as_u64()
            .unwrap();
        r["handoff"]["projections"][0]["first"]["right"]["case"]["candidate"] = json!(3 - old);
    });
    reject("handoff forced count", &|r| {
        let old = r["handoff"]["forced"].as_u64().unwrap();
        r["handoff"]["forced"] = json!(old + 1);
    });
    reject("price group joint", &|r| {
        let old = r["prices"]["groups"][0]["joint"][0][0].as_u64().unwrap();
        r["prices"]["groups"][0]["joint"][0][0] = json!(old + 1);
    });
    reject("price group ceiling", &|r| {
        let old = r["prices"]["groups"][0]["best_local_ns"][0].as_u64();
        r["prices"]["groups"][0]["best_local_ns"][0] = json!(old.map_or(0, |n| n + 1));
    });
    reject("price group equal hits", &|r| {
        let old = r["prices"]["groups"][0]["equal_price_counts"][0]
            .as_u64()
            .unwrap();
        r["prices"]["groups"][0]["equal_price_counts"][0] = json!(old + 1);
    });
    reject("price group arm", &|r| {
        r["prices"]["groups"][0]["arm"] = json!("stream");
    });
    reject("price group pending", &|r| {
        let old = r["prices"]["groups"][0]["pending"].as_bool().unwrap();
        r["prices"]["groups"][0]["pending"] = json!(!old);
    });
    reject("price group cold fit", &|r| {
        let old = r["prices"]["groups"][2]["cold_fit"].as_bool().unwrap();
        r["prices"]["groups"][2]["cold_fit"] = json!(!old);
    });
    reject("price group install stages", &|r| {
        let old = r["prices"]["groups"][0]["install_stages"].as_u64().unwrap();
        r["prices"]["groups"][0]["install_stages"] = json!(old + 1);
    });
    reject("price boundaries threshold", &|r| {
        let old = r["prices"]["boundaries"]["vote_thresholds"]
            .as_u64()
            .unwrap();
        r["prices"]["boundaries"]["vote_thresholds"] = json!(old + 1);
    });
    reject("price boundaries minimum", &|r| {
        let old = r["prices"]["boundaries"]["min_last_fit_ns"].as_u64();
        r["prices"]["boundaries"]["min_last_fit_ns"] = json!(old.map_or(1, |n| n + 1));
    });
    reject("price boundaries by arm", &|r| {
        let old = r["prices"]["boundaries"]["by_arm"][0]["cpu_bound_checked"]
            .as_u64()
            .unwrap();
        r["prices"]["boundaries"]["by_arm"][0]["cpu_bound_checked"] = json!(old + 1);
    });
    reject("price admitted", &|r| {
        let old = r["prices"]["admitted"].as_bool().unwrap();
        r["prices"]["admitted"] = json!(!old);
    });
    reject("price matrix groups", &|r| {
        let old = r["prices"]["matrix"]["groups"].as_u64().unwrap();
        r["prices"]["matrix"]["groups"] = json!(old + 1);
    });
    reject("price matrix extra bytes", &|r| {
        let old = r["prices"]["matrix"]["combined_extra_bytes"]
            .as_u64()
            .unwrap();
        r["prices"]["matrix"]["combined_extra_bytes"] = json!(old + 1);
    });
    reject("price warm extra base", &|r| {
        let old = r["prices"]["warm"]["extra_byte_base"].as_u64().unwrap();
        r["prices"]["warm"]["extra_byte_base"] = json!(old + 1);
    });
    reject("price cold order", &|r| {
        let old = r["prices"]["cold"]["order"].as_u64().unwrap();
        r["prices"]["cold"]["order"] = json!(old + 1);
    });
    reject("price cold report link", &|r| {
        r["prices"]["cold"]["report"]["links"][1]["points"][0]["first_fit"]["observations"][0]["space_fits"] =
            json!(false);
    });
    reject("price layout pin", &|r| {
        r["prices"]["layout_space_sha256"] = json!("0".repeat(64));
    });
    reject("price D063 pin", &|r| {
        r["prices"]["prices_sha256"] = json!("0".repeat(64));
    });
    reject("price evidence flag", &|r| {
        r["prices"]["qualification_evidence"] = json!(true);
    });
    reject("outer native pin", &|r| {
        r["native_space_sha256"] = json!("0".repeat(64));
    });
    reject("outer plan pin", &|r| {
        r["plan_sha256"] = json!("0".repeat(64));
    });
    reject("outer evidence flag", &|r| {
        r["qualification_evidence"] = json!(true);
    });
    reject("summary admitted", &|r| {
        let old = r["summary"]["admitted"].as_bool().unwrap();
        r["summary"]["admitted"] = json!(!old);
    });
    reject("summary forced", &|r| {
        let old = r["summary"]["forced"].as_u64().unwrap();
        r["summary"]["forced"] = json!(old + 1);
    });

    let prices_bytes = fs::read(prices_arg).unwrap();
    let routes_bytes = fs::read(routes_arg).unwrap();
    let mut bad_prices: Value = serde_json::from_slice(&prices_bytes).unwrap();
    let old = bad_prices["diagnostics"][0]["necessary_shared_gbps"]
        .as_u64()
        .unwrap();
    bad_prices["diagnostics"][0]["necessary_shared_gbps"] = json!(old + 1);
    let bad_prices_path = dir.path().join("bad-prices.json");
    write_json(&bad_prices_path, &bad_prices);
    let mut bad_routes: Value = serde_json::from_slice(&routes_bytes).unwrap();
    let old = bad_routes["summary"]["coordinates"].as_u64().unwrap();
    bad_routes["summary"]["coordinates"] = json!(old + 1);
    let bad_routes_path = dir.path().join("bad-routes.json");
    write_json(&bad_routes_path, &bad_routes);
    let mut bad_owner: Value = serde_json::from_slice(OWNER_BYTES).unwrap();
    let old = bad_owner["live"][0]["windows"][0]["budget_ns"]
        .as_u64()
        .unwrap();
    bad_owner["live"][0]["windows"][0]["budget_ns"] = json!(old + 1);
    let bad_owner_path = dir.path().join("bad-owner.json");
    write_json(&bad_owner_path, &bad_owner);
    let mut bad_layout: Value = serde_json::from_slice(LAYOUT_BYTES).unwrap();
    let old = bad_layout["samples"][0]["ledger_growth"].as_u64().unwrap();
    bad_layout["samples"][0]["ledger_growth"] = json!(old + 1);
    let bad_layout_path = dir.path().join("bad-layout.json");
    write_json(&bad_layout_path, &bad_layout);
    let mut bad_lifecycle: Value = serde_json::from_slice(LIFECYCLE_BYTES).unwrap();
    let old = bad_lifecycle["physical"]["votes"].as_u64().unwrap();
    bad_lifecycle["physical"]["votes"] = json!(old + 1);
    let bad_lifecycle_path = dir.path().join("bad-lifecycle.json");
    write_json(&bad_lifecycle_path, &bad_lifecycle);
    let mut bad_native: Value = serde_json::from_slice(NATIVE_BYTES).unwrap();
    bad_native["summary"]["ranked_probes"] = json!(55_041);
    let bad_native_path = dir.path().join("bad-native.json");
    write_json(&bad_native_path, &bad_native);
    let mut bad_plan: Value = plan.clone();
    bad_plan["qualification_evidence"] = json!(true);
    let bad_plan_path = dir.path().join("bad-plan.json");
    write_json(&bad_plan_path, &bad_plan);

    let base = [
        PLAN, prices_arg, routes_arg, OWNER, LAYOUT, LIFECYCLE, NATIVE,
    ];
    let mut wrong_price = base;
    wrong_price[1] = bad_prices_path.to_str().unwrap();
    let mut wrong_routes = base;
    wrong_routes[2] = bad_routes_path.to_str().unwrap();
    let mut wrong_owner = base;
    wrong_owner[3] = bad_owner_path.to_str().unwrap();
    let mut wrong_layout_file = base;
    wrong_layout_file[4] = bad_layout_path.to_str().unwrap();
    let mut wrong_lifecycle_file = base;
    wrong_lifecycle_file[5] = bad_lifecycle_path.to_str().unwrap();
    let mut wrong_native = base;
    wrong_native[6] = bad_native_path.to_str().unwrap();
    let mut wrong_plan = base;
    wrong_plan[0] = bad_plan_path.to_str().unwrap();
    let mut mixed_lifecycle = base;
    mixed_lifecycle[5] = LAYOUT;
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("wrong price evidence", causal_args(wrong_price, None)),
        ("wrong upstream evidence", causal_args(wrong_routes, None)),
        ("wrong owner evidence", causal_args(wrong_owner, None)),
        (
            "wrong layout evidence",
            causal_args(wrong_layout_file, None),
        ),
        (
            "wrong lifecycle evidence",
            causal_args(wrong_lifecycle_file, None),
        ),
        ("wrong native evidence", causal_args(wrong_native, None)),
        ("wrong plan evidence", causal_args(wrong_plan, None)),
        ("wrong lifecycle file", causal_args(mixed_lifecycle, None)),
    ];
    for (label, args) in &cases {
        expect_invalid(args, label);
    }
    let mut bad_flag = causal_args(base, None);
    bad_flag.extend_from_slice(&["--wave", "irrelevant"]);
    expect_invalid(&bad_flag, "unknown flag");
    let missing_args = [
        "causal-space",
        "--plan",
        PLAN,
        "--prices",
        prices_arg,
        "--upstream",
        routes_arg,
        "--owner",
        OWNER,
        "--layout",
        LAYOUT,
        "--lifecycle",
        LIFECYCLE,
    ];
    expect_invalid(&missing_args, "missing native flag");
    (mutations, cases.len() + 2)
}
