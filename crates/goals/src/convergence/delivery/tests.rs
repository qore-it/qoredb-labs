use super::*;
use serde_json::json;

const OWNER_RECEIPT: &[u8] = include_bytes!("../../../tests/fixtures/owner-066.receipt.json");
const OWNER_SPACE: &str = "cc3ac3a526854cff1636a9b67116e5bce54ae558f2b12c688bc8646488e9e110";

fn synthetic_plan() -> Value {
    json!({
        "schema": "qoredb-goals/delivery-plan/v1",
        "protocol_sha256": sha256_hex(PROTOCOL),
        "prices_sha256": sha256_hex(b"prices"),
        "upstream_sha256": sha256_hex(b"routes"),
        "owner_space_sha256": OWNER_SPACE,
        "owner_receipt_sha256": sha256_hex(b"receipt"),
        "check_bytes": CHECK_BYTES,
        "reply_bytes": REPLY_BYTES,
        "notice_bytes": NOTICE_BYTES,
        "tag_bytes": TAG_BYTES,
        "body_limit": BODY_LIMIT,
        "contexts": CONTEXTS,
        "repetitions": REPETITIONS,
        "qualification_evidence": false
    })
}

fn validate(plan: &Value) -> Result<()> {
    validate_plan(
        plan,
        b"prices",
        b"routes",
        OWNER_SPACE,
        &sha256_hex(b"receipt"),
    )
}

#[test]
fn plan_pins_and_constants_refuse_changes() {
    assert!(validate(&synthetic_plan()).is_ok());
    for (key, value) in [
        ("schema", json!("qoredb-goals/owner-plan/v1")),
        ("protocol_sha256", json!(sha256_hex(b"other"))),
        ("prices_sha256", json!(sha256_hex(b"other"))),
        ("upstream_sha256", json!(sha256_hex(b"other"))),
        ("owner_space_sha256", json!(sha256_hex(b"other"))),
        ("owner_receipt_sha256", json!(sha256_hex(b"other"))),
        ("check_bytes", json!(65)),
        ("reply_bytes", json!(159)),
        ("notice_bytes", json!(105)),
        ("tag_bytes", json!(15)),
        ("body_limit", json!(65535)),
        ("contexts", json!(5)),
        ("repetitions", json!(5)),
        ("qualification_evidence", json!(true)),
    ] {
        let mut plan = synthetic_plan();
        plan[key] = value;
        assert!(validate(&plan).is_err(), "accepted changed {key}");
    }
    let mut missing = synthetic_plan();
    missing.as_object_mut().unwrap().remove("notice_bytes");
    assert!(validate(&missing).is_err());
}

#[test]
fn owner_receipt_must_be_exact_compact_and_unqualified() {
    assert!(validate_receipt(OWNER_RECEIPT, OWNER_SPACE).is_ok());
    let mut trailing = OWNER_RECEIPT.to_vec();
    trailing.push(b'\n');
    assert!(validate_receipt(&trailing, OWNER_SPACE).is_err());
    let receipt: Value = serde_json::from_slice(OWNER_RECEIPT).unwrap();
    for key in [
        "qualification_evidence",
        "representative",
        "hardware_verified",
        "deployment_authorized",
    ] {
        let mut changed = receipt.clone();
        changed[key] = json!(true);
        let raw = serde_json::to_vec(&changed).unwrap();
        assert!(validate_receipt(&raw, OWNER_SPACE).is_err(), "{key}");
    }
    let mut wrong = receipt.clone();
    wrong["verified"] = json!(false);
    assert!(validate_receipt(&serde_json::to_vec(&wrong).unwrap(), OWNER_SPACE).is_err());
    let mut wrong = receipt;
    wrong["space_sha256"] = json!(sha256_hex(b"other"));
    assert!(validate_receipt(&serde_json::to_vec(&wrong).unwrap(), OWNER_SPACE).is_err());
    assert!(validate_receipt(OWNER_RECEIPT, &sha256_hex(b"other")).is_err());
}

#[test]
fn reserve_includes_one_source_and_three_bodies() {
    let extra = owner::MEMORY + 4 * BODY_LIMIT;
    assert_eq!(extra, 8_806_400 + 262_144);
    assert_eq!(extra, 9_068_544);
}

#[test]
fn cold_control_requires_all_seven_scenarios() {
    let audit = json!({
        "fits": true,
        "observations": (0..7).map(|_| json!({"resource":0,"memory_fits":true})).collect::<Vec<_>>()
    });
    let report = json!({
        "schema": "qoredb-goals/upstream-owner-reprice/v1",
        "prices": [
            {"route":"one-cycle","priority":"foreground","service":6,"shared_gbps":50,
             "points":[{"audit":audit}]},
            {"route":"two-fixed","priority":"foreground","service":7,"shared_gbps":100,
             "points":[{"audit":{"fits":false,"observations":(0..7).map(|_| json!({"resource":32,"memory_fits":false})).collect::<Vec<_>>()}}]}
        ]
    });
    assert!(cells::cold_fit(&report, 50).unwrap());
    assert!(!cells::cold_fit(&report, 100).unwrap());
    assert!(cells::cold_fit(&report, 75).is_err());
    let mut good = report;
    good["prices"][1]["points"][0]["audit"]["fits"] = json!(true);
    good["prices"][1]["points"][0]["audit"]["observations"] = json!(
        (0..7)
            .map(|_| json!({"resource":0,"memory_fits":true}))
            .collect::<Vec<_>>()
    );
    assert!(cells::cold_fit(&good, 50).unwrap());
    assert!(cells::cold_fit(&good, 100).unwrap());
    good["prices"][0]["points"][0]["audit"]["observations"] = json!([]);
    assert!(cells::cold_fit(&good, 50).is_err());
    assert!(cells::cold_fit(&good, 100).unwrap());
}
