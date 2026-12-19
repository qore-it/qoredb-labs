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
    study["routes"][2]["traffic"][4]["rx"][0] = json!(0);
    let wrong = serde_json::to_vec(&study).unwrap();
    fs::write(path, &wrong).unwrap();
    assert!(verify(&note.evidence_sha256, false).contains("digest changed"));
    assert!(verify(&sha256_hex(&wrong), false).contains("does not reproduce"));
    assert!(invoke(&dispatch_args(prices, path), false).contains("digest changed"));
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
