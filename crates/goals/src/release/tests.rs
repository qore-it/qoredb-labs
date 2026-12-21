use super::*;

#[test]
fn release_floor_is_not_the_research_goal() {
    let p = Plan::parse(DEFAULT).unwrap();
    let d = p.describe().unwrap();
    assert_eq!(p.target_logical_bytes, 3 * TB);
    assert_eq!(d["limits_configured"], false);
    assert_eq!(
        d["sizing_scenarios_not_evidence"][0]["three_copies_bytes"],
        9 * TB
    );
    assert_eq!(
        d["sizing_scenarios_not_evidence"][0]["provisioned_before_scratch_bytes"],
        11_250_000_000_000u64
    );
    assert_eq!(p.gate().unwrap().id(), PROFILE);
    assert_ne!(p.gate().unwrap().id(), crate::qoredb_gate().id());
    assert_eq!(crate::qoredb_policy().minimum_evidence_bytes, 2_000 * TB);
    assert_eq!(
        crate::qoredb_gate()
            .checks
            .iter()
            .filter(|c| c.mandatory)
            .count(),
        49
    );
}

#[test]
fn plan_refuses_a_token_sized_goal_or_implicit_approval() {
    let mut p = Plan::parse(DEFAULT).unwrap();
    for n in [0, 1, TB - 1, 10 * TB + 1, u64::MAX] {
        p.target_logical_bytes = n;
        assert!(p.validate().is_err());
    }
    for n in [TB, 5 * TB, 10 * TB] {
        p.target_logical_bytes = n;
        p.validate().unwrap();
    }
    for reserve in [0, 19, 81, 100, 255] {
        p.reserve_percent = reserve;
        assert!(p.describe().is_err());
    }
    let mut raw: Value = serde_json::from_slice(DEFAULT).unwrap();
    raw["approved"] = json!(true);
    assert!(Plan::parse(&serde_json::to_vec(&raw).unwrap()).is_err());
}

fn audit() -> Value {
    json!({"schema":"qoredb/release-audit/v1","scope":"main","version":env!("CARGO_PKG_VERSION"),"binary_sha256":sha256_hex(b"candidate"),
        "store_id":vec![7u8;16],"head":3,"events":4,"logical_payload_bytes":8,"stored_frame_bytes":129,
        "audit_pages":1,"feed_pages":1,"decoded_bytes":200,"feed_sha256":sha256_hex(b"events")})
}

fn backup() -> Value {
    json!({"store":{"store_id":vec![7u8;16],"head":3,"events":4,"logical_payload_bytes":8,
        "stored_frame_bytes":129,"recovery_mode":"scan"},"physical_bytes":65536,"sha256":sha256_hex(b"file")})
}

#[test]
fn drill_requires_both_audits_and_identical_offline_copies() {
    let files = [audit(), backup(), backup(), backup(), audit()];
    let run = |f: [Value; 5]| {
        let bytes = f.map(|v| serde_json::to_vec(&v).unwrap());
        Drill::check(bytes.each_ref().map(Vec::as_slice))
    };
    let good = run(files.clone()).unwrap();
    assert_eq!(good.minimum_peak_bytes, 196608);
    assert_eq!(good.logical_payload_bytes, 8);
    for i in 0..5 {
        let mut changed = files.clone();
        if i == 0 || i == 4 {
            changed[i]["feed_sha256"] = json!(sha256_hex(b"same-size different history"));
        } else {
            changed[i]["store"]["store_id"] = json!(vec![8u8; 16]);
        }
        assert!(run(changed).is_err());
    }
    let mut changed = files.clone();
    for i in [0, 4] {
        changed[i]["audit_pages"] = json!(0);
    }
    assert!(run(changed).is_err());
    let mut unbounded = files;
    for f in &mut unbounded[1..4] {
        f["physical_bytes"] = json!(u64::MAX);
    }
    assert!(run(unbounded).is_err());
}
