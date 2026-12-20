use super::*;

const GRID: &str = "../../docs/research/upstream-plan.json";

pub(super) fn replay(prices: &str) {
    let directory = tempfile::tempdir().unwrap();
    let report = directory.path().join("upstream.json");
    let path = report.to_str().unwrap();
    let produce = [
        "upstream-study",
        "--plan",
        GRID,
        "--prices",
        prices,
        "--out",
        path,
    ];
    let receipt: Value = serde_json::from_str(&invoke(&produce, true)).unwrap();
    let bytes = fs::read(path).unwrap();
    let note: DesignNote = serde_json::from_slice(include_bytes!(
        "../../../../docs/research/upstream-064.json"
    ))
    .unwrap();
    note.check_inputs(
        include_bytes!("../../../../docs/research/upstream-plan.json"),
        &bytes,
    )
    .unwrap();
    assert_eq!(receipt["verified"], false);
    assert_eq!(receipt["sha256"], note.evidence_sha256);
    assert_eq!(
        receipt["prices_sha256"],
        sha256_hex(&fs::read(prices).unwrap())
    );
    let verify = |digest: &str, ok| {
        invoke(
            &[
                "verify-upstream",
                "--plan",
                GRID,
                "--prices",
                prices,
                "--report",
                path,
                "--sha256",
                digest,
            ],
            ok,
        )
    };
    let verified: Value = serde_json::from_str(&verify(&note.evidence_sha256, true)).unwrap();
    assert_eq!(verified["verified"], true);
    assert_eq!(verified["summary"], receipt["summary"]);
    let mut study: Value = serde_json::from_slice(&bytes).unwrap();
    let summary = &study["summary"];
    assert_eq!(summary["coordinates"], 4000);
    assert_eq!(summary["trials"], 758851);
    assert_eq!(summary["audited_phases"], 4784692);
    let rates = summary["prices"].as_array().unwrap();
    assert!(rates.iter().all(|q| q["recorded_at_probe"] == 0));
    for (case, speed, n) in [
        ("separate", 100, 8),
        ("shared", 40, 0),
        ("shared", 50, 2),
        ("shared", 100, 6),
        ("common-cut", 100, 0),
        ("compute", 100, 4),
    ] {
        let r = rates
            .iter()
            .find(|r| r["case"] == case && r["gbps"] == speed)
            .unwrap();
        assert_eq!(r["submitted_at_probe"], n);
    }
    assert_eq!(study["clocks"][5]["min_prefix"], 5);
    assert_eq!(study["clocks"][6]["min_prefix"], 3);
    assert_eq!(study["clocks"][6]["recorded"]["max_ns"], 24392);
    assert_eq!(study["clocks"][6]["submitted"]["max_ns"], 40776);
    let rows = study["prices"].as_array().unwrap();
    let witness = |name: &str| {
        let row = rows
            .iter()
            .find(|r| r["route"] == name && r["priority"] == "foreground")
            .unwrap();
        &row["bands"][7]["witnesses"][0]
    };
    assert_eq!(witness("direct")["failed"]["reason"], "ingress_bytes");
    assert_eq!(witness("one-fixed")["failed"]["reason"], "helper");
    assert_eq!(witness("one-cycle")["failed_at"], json!([199, 2, 11]));
    assert_eq!(witness("one-cycle")["failed"]["week"], 236_815_223_920u64);
    assert_eq!(witness("two-fixed")["point"], json!([179, 2, 11]));
    assert!(invoke(&produce, false).contains("fresh report"));
    assert_eq!(fs::read(path).unwrap(), bytes);
    dispatch_space(prices, path);
    owner_space(prices, path);
    delivery_space(prices, path);
    online_space(prices, path);
    layout_space(prices, path);
    study["routes"][2]["traffic"][4]["rx"][0] = json!(0);
    let wrong = serde_json::to_vec(&study).unwrap();
    fs::write(path, &wrong).unwrap();
    assert!(verify(&note.evidence_sha256, false).contains("digest changed"));
    assert!(verify(&sha256_hex(&wrong), false).contains("does not reproduce"));
    assert!(invoke(&dispatch_args(prices, path), false).contains("digest changed"));
    assert!(invoke(&owner_args(prices, path), false).contains("digest changed"));
    assert!(invoke(&delivery_args(prices, path), false).contains("digest changed"));
    assert!(invoke(&online_args(prices, path), false).contains("digest changed"));
    assert!(invoke(&layout_args(prices, path), false).contains("digest changed"));
}

fn layout_args<'a>(prices: &'a str, routes: &'a str) -> [&'a str; 9] {
    let mut args = online_args(prices, routes);
    args[0] = "layout-space";
    args[2] = "../../docs/research/layout-plan.json";
    args
}

fn layout_space(prices: &str, routes: &str) {
    let mut args = layout_args(prices, routes);
    let q: Value = serde_json::from_str(&invoke(&args, true)).unwrap();
    assert_eq!(q["schema"], "qoredb-goals/layout-space/v1");
    super::lifecycle::replay(prices, routes, &q);
    super::native_checks::replay(prices, routes, &q);
    super::causal_checks::replay(prices, routes, &q);
    assert_eq!(
        sha256_hex(&serde_json::to_vec(&q).unwrap()),
        "343fbe2b8ac3024e39d810d72e974d320c15d5eea1f17c24e0be6ae979310eb6"
    );
    assert_eq!(q["additional_reserved_bytes"], 9_854_976);
    assert_eq!(q["rows"].as_array().unwrap().len(), 896);
    let cells = q["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 9216);
    for c in cells {
        assert_eq!(c["next_ns"], c["max_step_ns"].as_u64().map_or(0, |n| n + 1));
        assert_eq!(c["one"][1], false);
        assert_eq!(c["two"], json!([false, false, false]));
    }
    for (name, bound) in [("view", 20849), ("index", 19233)] {
        let best = cells
            .iter()
            .filter(|c| {
                c["g"] == 100
                    && c["pending"] == false
                    && c["late"] == true
                    && c["path"] == name
                    && c["arm"] == "both"
            })
            .filter_map(|c| c["max_step_ns"].as_u64())
            .max();
        assert_eq!(best, Some(bound));
    }
    args[8] = prices;
    assert!(invoke(&args, false).contains("digest changed"));
}

fn online_args<'a>(prices: &'a str, routes: &'a str) -> [&'a str; 9] {
    let mut args = delivery_args(prices, routes);
    args[0] = "online-space";
    args[2] = "../../docs/research/online-plan.json";
    args
}

fn online_space(prices: &str, routes: &str) {
    let mut args = online_args(prices, routes);
    let study: Value = serde_json::from_str(&invoke(&args, true)).unwrap();
    assert_eq!(study["schema"], "qoredb-goals/online-space/v1");
    assert_eq!(
        sha256_hex(&serde_json::to_vec(&study).unwrap()),
        "5f2e83944fdddc9eb6fd34bde045a7828757d905a8b87406bfb54f35d89d6aa0"
    );
    assert_eq!(study["additional_reserved_bytes"], 9_592_832);
    assert_eq!(study["cold"]["summary"]["retained_fits"], 9);
    let rows = &study["summary"]["joint"]["by_step"];
    assert_eq!(
        rows[0]["links"]["100"]["serial"]["one"],
        json!({"both":15,"neither":128,"view_only":1,"index_only":0})
    );
    let cells = study["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 2304);
    for c in cells {
        assert_eq!(c["next_ns"], c["max_step_ns"].as_u64().map_or(0, |n| n + 1));
        assert_eq!(c["one"][1], false);
        assert_eq!(c["two"], json!([false, false, false]));
    }
    args[8] = routes;
    assert!(invoke(&args, false).contains("digest changed"));
}

fn delivery_args<'a>(prices: &'a str, routes: &'a str) -> [&'a str; 9] {
    [
        "delivery-space",
        "--plan",
        "../../docs/research/delivery-plan.json",
        "--prices",
        prices,
        "--upstream",
        routes,
        "--owner",
        "tests/fixtures/owner-066.receipt.json",
    ]
}

fn delivery_space(prices: &str, routes: &str) {
    let mut args = delivery_args(prices, routes);
    let study: Value = serde_json::from_str(&invoke(&args, true)).unwrap();
    assert_eq!(study["schema"], "qoredb-goals/delivery-space/v1");
    assert_eq!(
        sha256_hex(&serde_json::to_vec(&study).unwrap()),
        "d0cd0305c0cd269f7953a52c6c25bfff5984f7e7de93445208a32b43247a9265"
    );
    assert_eq!(
        study["summary"]["joint"]["by_step"][1]["serial"],
        json!({"push":3,"fetch":1})
    );
    assert_eq!(study["additional_reserved_bytes"], 9_068_544);
    let rows = study["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 224);
    let scalar = |arm: &str, late: bool| {
        rows.iter()
            .find(|r| {
                r["g"] == 100
                    && r["late"] == late
                    && r["pending"] == false
                    && r["label"] == "Reply:2"
                    && r["arm"] == arm
            })
            .unwrap()
    };
    assert_eq!(scalar("push", true)["bytes"], 56422);
    assert_eq!(scalar("fetch", false)["bytes"], 32054);
    assert_eq!(scalar("fetch", true)["bytes"], 56838);
    let cells = study["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 2304);
    for x in cells {
        assert_eq!(x["fits"][2], false);
        assert_eq!(x["next_ns"], x["max_step_ns"].as_u64().map_or(0, |v| v + 1));
    }
    args[8] = prices;
    assert!(invoke(&args, false).contains("digest changed"));
}

fn owner_args<'a>(prices: &'a str, routes: &'a str) -> [&'a str; 7] {
    [
        "owner-space",
        "--plan",
        "../../docs/research/owner-plan.json",
        "--prices",
        prices,
        "--upstream",
        routes,
    ]
}

fn owner_space(prices: &str, routes: &str) {
    let output = invoke(&owner_args(prices, routes), true);
    let report: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(
        sha256_hex(&serde_json::to_vec(&report).unwrap()),
        "cc3ac3a526854cff1636a9b67116e5bce54ae558f2b12c688bc8646488e9e110"
    );
    assert_eq!(report["order_bps"], 444470339);
    assert_eq!(report["additional_reserved_bytes"], 8_806_400);
    assert_eq!(report["cold"]["summary"]["retained_fits"], 9);
    assert_eq!(report["cold"]["summary"]["retained_no_fit"], 11);
    for (k, limit) in [1117, 3079, 1450, 3750].into_iter().enumerate() {
        let link = &report["links"][k];
        assert_eq!(link["rows"][8]["tag_bytes"], 640);
        assert_eq!(link["rows"][5]["tag_bytes"], 208);
        let v = link["limits"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["step_ns"] == 32000 && r["flight_ns"] == 1000)
            .unwrap();
        assert_eq!(v["max_round_ns"], limit);
        assert_eq!(v["next_ns"], limit + 1);
        assert!(v["next_used_ns"].as_u64().unwrap() > v["budget_ns"].as_u64().unwrap());
    }
}

fn dispatch_args<'a>(prices: &'a str, routes: &'a str) -> [&'a str; 7] {
    [
        "dispatch-space",
        "--plan",
        "../../docs/research/dispatch-plan.json",
        "--prices",
        prices,
        "--upstream",
        routes,
    ]
}

fn dispatch_space(prices: &str, routes: &str) {
    let data = invoke(&dispatch_args(prices, routes), true);
    let report: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(
        sha256_hex(&serde_json::to_vec(&report).unwrap()),
        "4a90458659d2f78a1a6ae90dff82d300392c6f88472526bdeea9914321fa40b3"
    );
    assert_eq!(report["qualification_evidence"], false);
    assert_eq!(report["additional_cpu_contexts"], 4);
    assert_eq!(report["additional_reserved_bytes"], 8_781_824);
    assert_eq!(report["controls"][1]["cold_allocations"], json!([]));
    assert_eq!(report["controls"][4]["cold_allocations"], json!([]));
    for (k, turns, serial, pending) in [(0, 1563, 1126, 3087), (1, 1728, 1456, 3755)] {
        let scan = &report["clocks"]["scenarios"][k]["scan"];
        let flight = scan["flight"]
            .as_array()
            .unwrap()
            .iter()
            .find(|q| q["schedule"] == "scalar" && q["device_ns"] == 32000 && q["local_pct"] == 100)
            .unwrap();
        assert_eq!(flight["max_flight_ns"], turns);
        assert_eq!(flight["next_ns"], turns + 1);
        for (schedule, ns) in [("scalar", serial), ("group7", pending)] {
            let dispatch = scan["dispatch"]
                .as_array()
                .unwrap()
                .iter()
                .find(|q| {
                    q["schedule"] == schedule
                        && q["device_ns"] == 32000
                        && q["local_pct"] == 100
                        && q["flight_ns"] == 1000
                })
                .unwrap();
            assert_eq!(dispatch["max_dispatch_ns"], ns);
            assert_eq!(dispatch["next_ns"], ns + 1);
        }
    }
}
