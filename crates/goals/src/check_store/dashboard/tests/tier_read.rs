use super::*;

fn frame(field: &str, value: serde_json::Value) -> Vec<u8> {
    let mut forged: Value = serde_json::from_slice(&report(11, &[], 1, 2)).unwrap();
    forged["tier_read"][field] = value;
    serde_json::to_vec(&forged).unwrap()
}

#[test]
fn verified_frame_reads_extend_v10_without_losing_evidence() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(10, &[], 1, 1)).unwrap();
    let current = report(11, &[], 1, 2);
    for (field, value) in [
        ("backfill_through", json!(9)),
        ("backfill_proof_bytes", json!(591)),
        ("published_ranges", json!(6)),
        ("published_lag", json!(1)),
        ("covered_frame_reads", json!(11)),
        ("retry_frame_reads", json!(0)),
        ("feed_whole", json!(0)),
        ("damaged_files", json!(3)),
        ("missing_open_rejections", json!(1)),
        ("changed_point_ranges", json!(1)),
        ("interior_ranges", json!(0)),
        ("narrow_probes", json!(13)),
        ("audit_rejections", json!(4)),
        ("intact_points", json!(11)),
        ("restored_head", json!(13)),
        ("unbound_reads", json!(1)),
    ] {
        assert!(record(dir.path(), &frame(field, value)).is_err(), "{field}");
    }
    let mut absent: Value = serde_json::from_slice(&current).unwrap();
    absent.as_object_mut().unwrap().remove("tier_read");
    assert!(record(dir.path(), &serde_json::to_vec(&absent).unwrap()).is_err());
    record(dir.path(), &current).unwrap();
    let view = projection(&load(dir.path()).unwrap());
    assert_eq!(view["entries"], 2);
    assert_eq!(view["latest"]["counts"]["total"], 117);
    assert_eq!(view["goals"][0]["current"]["total"], 43);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 8);
    assert!(view["timeline"][0]["metrics"].get("tier_read").is_none());
    assert_eq!(view["observed"]["tier_read"]["backfill_proof_bytes"], 592);
    assert_eq!(view["observed"]["tier_read"]["covered_points"], 12);
    assert!(!serde_json::to_string(&view).unwrap().contains("private"));
}

#[test]
fn frame_evidence_requires_its_own_passing_check() {
    let dir = tempdir().unwrap();
    let bytes = report(11, &[("tier.frame_damage", "unchecked")], 1, 1);
    let mut value: Value = serde_json::from_slice(&bytes).unwrap();
    value["tier_read"] = json!(crate::check_store::tier_read::fixture());
    assert!(record(dir.path(), &serde_json::to_vec(&value).unwrap()).is_err());
}
