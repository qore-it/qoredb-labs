use super::*;

#[test]
fn sealing_counts_survive_v8_and_reject_inconsistent_prefixes() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(8, &[], 1, 1)).unwrap();
    let current = report(9, &[], 1, 2);
    for field in [
        "packed_before_kill",
        "resumed_transactions",
        "caps_max_batch_transactions",
        "directory_bytes",
    ] {
        let mut forged: Value = serde_json::from_slice(&current).unwrap();
        forged["partition"][field] = json!(1);
        assert!(record(dir.path(), &serde_json::to_vec(&forged).unwrap()).is_err());
    }
    record(dir.path(), &current).unwrap();
    let view = projection(&load(dir.path()).unwrap());
    assert_eq!(view["entries"], 2);
    assert_eq!(view["latest"]["counts"]["total"], 100);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 10);
    assert!(view["timeline"][0]["metrics"].get("partition").is_none());
    assert_eq!(view["observed"]["partition"]["resumed_transactions"], 3);
}
