use super::*;

fn write_json(path: &std::path::Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn expect_invalid(args: &[&str], label: &str) {
    let err = invoke(args, false).to_ascii_lowercase();
    assert!(
        err.contains("digest")
            || err.contains("changed")
            || err.contains("flag")
            || err.contains("required")
            || err.contains("missing")
            || err.contains("invalid"),
        "{label}: {err}"
    );
}
pub(super) fn run(
    prices: &str,
    routes: &str,
    report: &Value,
    expected: &Expected,
) -> (usize, usize) {
    let directory = tempfile::tempdir().unwrap();
    let mut mutations = 0usize;
    let mut reject = |label: &str, mutate: &dyn Fn(&mut Value)| {
        let mut copy = report.clone();
        mutate(&mut copy);
        let err =
            validate_report(&copy, expected).expect_err(&format!("mutation {label} was accepted"));
        assert!(!err.is_empty(), "{label}");
        mutations += 1;
    };
    reject("group best local", &|r| {
        let old = r["prices"]["groups"][0]["best_local_ns"][0]
            .as_u64()
            .unwrap();
        r["prices"]["groups"][0]["best_local_ns"][0] = json!(old + 1);
    });
    reject("group absent local", &|r| {
        r["prices"]["groups"][0]["best_local_ns"][1] = json!(0);
    });
    reject("group joint", &|r| {
        let old = r["prices"]["groups"][0]["joint"][0][0].as_u64().unwrap();
        r["prices"]["groups"][0]["joint"][0][0] = json!(old + 1);
    });
    reject("group equal hits", &|r| {
        r["prices"]["groups"][0]["equal_price_counts"][0] = json!(1);
    });
    reject("group paired", &|r| {
        r["prices"]["groups"][0]["paired"] = json!(143);
    });
    reject("group cold fit", &|r| {
        r["prices"]["groups"][0]["cold_fit"] = json!(false);
    });
    reject("private group form", &|r| {
        r["prices"]["groups"][48]["form"] = json!("native");
    });
    reject("boundary threshold count", &|r| {
        let old = r["prices"]["boundaries"]["vote_thresholds"]
            .as_u64()
            .unwrap();
        r["prices"]["boundaries"]["vote_thresholds"] = json!(old + 1);
    });
    reject("boundary min last fit", &|r| {
        let old = r["prices"]["boundaries"]["min_last_fit_ns"]
            .as_u64()
            .unwrap();
        r["prices"]["boundaries"]["min_last_fit_ns"] = json!(old + 1);
    });
    reject("boundary by-form form", &|r| {
        r["prices"]["boundaries"]["by_form"][0]["form"] = json!("private");
    });
    reject("admitted verdict", &|r| {
        r["prices"]["admitted"] = json!(false);
    });
    reject("matrix groups", &|r| {
        r["prices"]["matrix"]["groups"] = json!(59);
    });
    reject("cold rate", &|r| {
        let old = r["prices"]["cold"]["hot"].as_u64().unwrap();
        r["prices"]["cold"]["hot"] = json!(old + 1);
    });
    reject("warm byte base", &|r| {
        let old = r["prices"]["warm"]["extra_byte_base"].as_u64().unwrap();
        r["prices"]["warm"]["extra_byte_base"] = json!(old + 1);
    });
    reject("prices layout pin", &|r| {
        r["prices"]["layout_space_sha256"] = json!("0".repeat(64));
    });
    reject("prices evidence flag", &|r| {
        r["prices"]["qualification_evidence"] = json!(true);
    });
    reject("program safe", &|r| {
        r["synthesis"]["programs"][0]["safe"] = json!(false);
    });
    reject("program witness debt", &|r| {
        let old = r["synthesis"]["programs"][1]["first_failure"]["debt"]
            .as_u64()
            .unwrap();
        r["synthesis"]["programs"][1]["first_failure"]["debt"] = json!(old + 1);
    });
    reject("program peak", &|r| {
        let old = r["synthesis"]["programs"][2]["peak"].as_u64().unwrap();
        r["synthesis"]["programs"][2]["peak"] = json!(old + 1);
    });
    reject("release mask", &|r| {
        let old = r["synthesis"]["release"]["mask"].as_u64().unwrap();
        r["synthesis"]["release"]["mask"] = json!(old ^ 8);
    });
    reject("release worlds", &|r| {
        let old = r["synthesis"]["release"]["worlds"].as_u64().unwrap();
        r["synthesis"]["release"]["worlds"] = json!(old - 1);
    });
    reject("release table answer", &|r| {
        let old = r["synthesis"]["release"]["table"][0][1][0]
            .as_bool()
            .unwrap();
        r["synthesis"]["release"]["table"][0][1][0] = json!(!old);
    });
    reject("release kept", &|r| {
        r["synthesis"]["release"]["kept"][0] = json!("wrong");
    });
    reject("counterexample must_hit", &|r| {
        let old = r["synthesis"]["release"]["counterexamples"][0]["must_hit"]
            .as_u64()
            .unwrap();
        r["synthesis"]["release"]["counterexamples"][0]["must_hit"] = json!(old + 1);
    });
    reject("counterexample answer", &|r| {
        let old = r["synthesis"]["release"]["counterexamples"][0]["left_result"][0]
            .as_bool()
            .unwrap();
        r["synthesis"]["release"]["counterexamples"][0]["left_result"][0] = json!(!old);
    });
    reject("synthesis safe count", &|r| {
        let old = r["synthesis"]["safe"].as_u64().unwrap();
        r["synthesis"]["safe"] = json!(old + 1);
    });
    reject("summary guard mask", &|r| {
        let old = r["summary"]["guard_mask"].as_u64().unwrap();
        r["summary"]["guard_mask"] = json!(old + 1);
    });
    reject("summary programs", &|r| {
        r["summary"]["programs"] = json!(20);
    });
    reject("summary admitted", &|r| {
        r["summary"]["admitted"] = json!(false);
    });
    reject("plan pin", &|r| {
        r["plan_sha256"] = json!("0".repeat(64));
    });
    reject("source pin", &|r| {
        r["source_sha256"] = json!("0".repeat(64));
    });
    reject("observed ledger", &|r| {
        let old = r["observed"][0]["ledger"].as_u64().unwrap();
        r["observed"][0]["ledger"] = json!(old + 1);
    });
    reject("outer evidence flag", &|r| {
        r["qualification_evidence"] = json!(true);
    });

    let prices_bytes = fs::read(prices).unwrap();
    let routes_bytes = fs::read(routes).unwrap();
    let mut bad_prices: Value = serde_json::from_slice(&prices_bytes).unwrap();
    let old = bad_prices["diagnostics"][0]["necessary_shared_gbps"]
        .as_u64()
        .unwrap();
    bad_prices["diagnostics"][0]["necessary_shared_gbps"] = json!(old + 1);
    let bad_prices_path = directory.path().join("bad-prices.json");
    write_json(&bad_prices_path, &bad_prices);
    let mut bad_routes: Value = serde_json::from_slice(&routes_bytes).unwrap();
    let old = bad_routes["summary"]["coordinates"].as_u64().unwrap();
    bad_routes["summary"]["coordinates"] = json!(old + 1);
    let bad_routes_path = directory.path().join("bad-routes.json");
    write_json(&bad_routes_path, &bad_routes);
    let mut bad_owner: Value = serde_json::from_slice(OWNER_BYTES).unwrap();
    let old = bad_owner["live"][0]["windows"][0]["budget_ns"]
        .as_u64()
        .unwrap();
    bad_owner["live"][0]["windows"][0]["budget_ns"] = json!(old + 1);
    let bad_owner_path = directory.path().join("bad-owner.json");
    write_json(&bad_owner_path, &bad_owner);
    let mut bad_layout: Value = serde_json::from_slice(LAYOUT_BYTES).unwrap();
    let old = bad_layout["samples"][0]["ledger_growth"].as_u64().unwrap();
    bad_layout["samples"][0]["ledger_growth"] = json!(old + 1);
    let bad_layout_path = directory.path().join("bad-layout.json");
    write_json(&bad_layout_path, &bad_layout);
    let mut bad_lifecycle: Value = serde_json::from_slice(LIFECYCLE_BYTES).unwrap();
    let old = bad_lifecycle["physical"]["votes"].as_u64().unwrap();
    bad_lifecycle["physical"]["votes"] = json!(old + 1);
    let bad_lifecycle_path = directory.path().join("bad-lifecycle.json");
    write_json(&bad_lifecycle_path, &bad_lifecycle);
    let mut bad_plan: Value = serde_json::from_slice(PLAN_BYTES).unwrap();
    bad_plan["record_bytes"] = json!(28_673);
    let bad_plan_path = directory.path().join("bad-plan.json");
    write_json(&bad_plan_path, &bad_plan);

    let input_cases: Vec<(&str, Vec<&str>)> = vec![
        (
            "wrong price",
            native_args(
                PLAN,
                bad_prices_path.to_str().unwrap(),
                routes,
                OWNER,
                LAYOUT,
                LIFECYCLE,
                None,
            ),
        ),
        (
            "wrong upstream",
            native_args(
                PLAN,
                prices,
                bad_routes_path.to_str().unwrap(),
                OWNER,
                LAYOUT,
                LIFECYCLE,
                None,
            ),
        ),
        (
            "wrong owner evidence",
            native_args(
                PLAN,
                prices,
                routes,
                bad_owner_path.to_str().unwrap(),
                LAYOUT,
                LIFECYCLE,
                None,
            ),
        ),
        (
            "wrong layout evidence",
            native_args(
                PLAN,
                prices,
                routes,
                OWNER,
                bad_layout_path.to_str().unwrap(),
                LIFECYCLE,
                None,
            ),
        ),
        (
            "wrong lifecycle evidence",
            native_args(
                PLAN,
                prices,
                routes,
                OWNER,
                LAYOUT,
                bad_lifecycle_path.to_str().unwrap(),
                None,
            ),
        ),
        (
            "wrong plan evidence",
            native_args(
                bad_plan_path.to_str().unwrap(),
                prices,
                routes,
                OWNER,
                LAYOUT,
                LIFECYCLE,
                None,
            ),
        ),
        (
            "wrong lifecycle file",
            native_args(PLAN, prices, routes, OWNER, LAYOUT, LAYOUT, None),
        ),
    ];
    for (label, args) in &input_cases {
        expect_invalid(args, label);
    }
    let mut bad_flag = native_args(PLAN, prices, routes, OWNER, LAYOUT, LIFECYCLE, None);
    bad_flag.extend_from_slice(&["--wave", "irrelevant"]);
    expect_invalid(&bad_flag, "unknown flag");
    let missing = [
        "native-space",
        "--plan",
        PLAN,
        "--prices",
        prices,
        "--upstream",
        routes,
        "--owner",
        OWNER,
        "--layout",
        LAYOUT,
    ];
    expect_invalid(&missing, "missing lifecycle flag");
    (mutations, input_cases.len() + 2)
}
