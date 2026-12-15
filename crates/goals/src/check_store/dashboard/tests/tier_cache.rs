use super::*;

fn forged(field: &str, value: Value) -> Vec<u8> {
    let mut report: Value = serde_json::from_slice(&report(12, &[], 1, 2)).unwrap();
    report["tier_cache"][field] = value;
    serde_json::to_vec(&report).unwrap()
}

#[test]
fn transient_cache_extends_v11_without_losing_frame_evidence() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(11, &[], 1, 1)).unwrap();
    let current = report(12, &[], 1, 2);
    for (field, value) in [
        ("budget_bytes", json!(448)),
        ("protected_limit", json!(336)),
        ("entry_limit", json!(8_191)),
        ("cold_misses", json!(2)),
        ("cold_admissions", json!(0)),
        ("cold_whole_bytes", json!(0)),
        ("hits", json!(1)),
        ("hit_frame_bytes", json!(0)),
        ("saved_bytes", json!(1_791)),
        ("evictions", json!(1)),
        ("promotions", json!(2)),
        ("demotions", json!(2)),
        ("resident_ranges", json!(2)),
        ("resident_bytes", json!(225)),
        ("protected_ranges", json!(1)),
        ("protected_bytes", json!(224)),
        ("oversized", json!(3)),
        ("singletons", json!(3)),
        ("races", json!(1)),
        ("isolation_reads", json!(3)),
        ("isolation_events", json!(1)),
        ("restart_misses", json!(0)),
        ("restart_hits", json!(1)),
        ("durable_unchanged", json!(0)),
        ("durable_proof_bytes", json!(591)),
        ("durable_hits", json!(1)),
        ("durable_misses", json!(1)),
        ("damaged_refusals", json!(0)),
        ("fenced", json!(0)),
    ] {
        assert!(
            record(dir.path(), &forged(field, value)).is_err(),
            "{field}"
        );
    }
    let mut absent: Value = serde_json::from_slice(&current).unwrap();
    absent.as_object_mut().unwrap().remove("tier_cache");
    assert!(record(dir.path(), &serde_json::to_vec(&absent).unwrap()).is_err());
    record(dir.path(), &current).unwrap();
    let view = projection(&load(dir.path()).unwrap());
    assert_eq!(view["entries"], 2);
    assert_eq!(view["latest"]["counts"]["total"], 125);
    assert_eq!(view["goals"][0]["current"]["total"], 51);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 8);
    assert!(view["timeline"][0]["metrics"].get("tier_cache").is_none());
    assert_eq!(view["observed"]["tier_cache"]["budget_bytes"], 300);
    assert_eq!(view["observed"]["tier_cache"]["saved_bytes"], 3_840);
    assert_eq!(view["observed"]["tier_cache"]["durable_proof_bytes"], 592);
    assert!(!serde_json::to_string(&view).unwrap().contains("private"));
}

#[test]
fn cache_evidence_requires_its_own_passing_check() {
    let dir = tempdir().unwrap();
    let bytes = report(12, &[("tier.cache_damage", "unchecked")], 1, 1);
    let mut value: Value = serde_json::from_slice(&bytes).unwrap();
    value["tier_cache"] = json!(crate::check_store::tier_cache::fixture());
    assert!(record(dir.path(), &serde_json::to_vec(&value).unwrap()).is_err());
}

#[test]
fn an_earlier_cache_failure_keeps_its_report_recordable() {
    let dir = tempdir().unwrap();
    let bytes = report(
        12,
        &[
            ("tier.cache_miss_hit", "fail"),
            ("tier.cache_damage", "unchecked"),
        ],
        1,
        1,
    );
    record(dir.path(), &bytes).unwrap();
    let view = projection(&load(dir.path()).unwrap());
    assert_eq!(view["goals"][0]["failed"], json!(["tier.cache_miss_hit"]));
    assert!(view["observed"].get("tier_cache").is_none());
}
