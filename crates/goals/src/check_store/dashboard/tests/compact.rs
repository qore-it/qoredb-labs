use super::*;

fn forged(bytes: &[u8], change: &dyn Fn(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(bytes).unwrap();
    change(&mut value);
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn v15_evidence_is_required_and_historical_entries_stay_readable() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(14, &[], 1, 1)).unwrap();
    let bytes = report(15, &[], 1, 2);
    assert!(record(dir.path(), &forged(&bytes, &|r| r["compact"] = Value::Null)).is_err());
    assert!(
        record(
            dir.path(),
            &forged(&bytes, &|r| r["tier_donors"] = Value::Null)
        )
        .is_err()
    );

    for (field, value) in [
        ("saved_bytes", json!(721)),
        ("output_bytes", json!(2_641)),
        ("input_bytes", json!(3_361)),
        ("stored", json!(2_641)),
        ("compacted", json!(8)),
        ("replay_checks", json!(26)),
    ] {
        let bad = forged(&bytes, &|r| r["compact"][field] = value.clone());
        assert!(record(dir.path(), &bad).is_err(), "compact {field}");
    }
    for (field, value) in [
        ("lost_bytes", json!(999)),
        ("balanced_donor", json!(6)),
        ("donor_load", json!([0, 0, 1, 0, 0, 0, 0, 0])),
        ("unassigned_reads", json!(1)),
    ] {
        let bad = forged(&bytes, &|r| r["tier_donors"][field] = value.clone());
        assert!(record(dir.path(), &bad).is_err(), "donor {field}");
    }
    let mut failed: Value = serde_json::from_slice(&bytes).unwrap();
    failed["checks"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["id"] == json!("tier.pool_donor_second"))
        .unwrap()["status"] = json!("unchecked");
    let passed = failed["counts"]["passed"].as_u64().unwrap() - 1;
    let unchecked = failed["counts"]["unchecked"].as_u64().unwrap() + 1;
    failed["counts"]["passed"] = json!(passed);
    failed["counts"]["unchecked"] = json!(unchecked);
    failed["status"] = json!("failed");
    assert!(record(dir.path(), &serde_json::to_vec(&failed).unwrap()).is_err());

    record(dir.path(), &bytes).unwrap();
    let history = load(dir.path()).unwrap();
    let view = projection(&history);
    assert_eq!(view["entries"], 2);
    assert_eq!(view["latest"]["counts"]["total"], 151);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 9);
    assert_eq!(view["observed"]["compact"]["saved_bytes"], 2_721);
    assert_eq!(view["observed"]["tier_donors"]["second_selected"], 4);
    assert!(view["timeline"][0]["metrics"].get("compact").is_none());
    assert!(view["timeline"][0]["metrics"].get("tier_donors").is_none());
}
