use super::*;

fn forged(bytes: &[u8], change: &dyn Fn(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(bytes).unwrap();
    change(&mut value);
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn v16_coded_evidence_is_required_exact_and_appended_to_history() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(15, &[], 1, 1)).unwrap();
    let bytes = report(16, &[], 1, 2);
    assert!(
        record(
            dir.path(),
            &forged(&bytes, &|r| r["tier_code"] = Value::Null)
        )
        .is_err()
    );
    for (field, value) in [
        ("seed_created", json!(15)),
        ("seed_source_bytes", json!(10_239)),
        ("placement_created", json!(15)),
        ("read_shards", json!(3)),
        ("read_slot_bytes", json!([2048, 2048, 0, 0, 0, 0, 0, 0])),
        ("read_slot_bytes", json!([1024, 0, 1024, 0, 0, 0, 0, 0])),
        ("shard_bytes", json!([u64::MAX, 1376, 1172, 1548])),
        ("external_ranges", json!(u64::MAX)),
        ("repair_group", json!(2)),
        ("loss_cases", json!(5)),
        ("loss_survivors", json!([12, 10, 9, 6, 5, 4])),
        ("failover_pairs", json!(12)),
        ("failover_bytes", json!(1)),
        ("invalid_lengths", json!(0)),
        ("exhaustion_refusals", json!(1)),
        ("repair_created", json!(5)),
        ("repair_read_bytes", json!(19_600)),
        ("repair_source_repaired", json!(2)),
        ("repair_refusals", json!(6)),
        ("backup_answers", json!(26)),
        ("switch_answers", json!(26)),
    ] {
        let bad = forged(&bytes, &|r| r["tier_code"][field] = value.clone());
        assert!(record(dir.path(), &bad).is_err(), "coded {field}");
    }
    for id in ["tier.code_seed", "tier.code_repair", "tier.code_audit"] {
        let unchecked = forged(&bytes, &|r| {
            let check = r["checks"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|c| c["id"] == json!(id))
                .unwrap();
            check["status"] = json!("unchecked");
            let passed = r["counts"]["passed"].as_u64().unwrap() - 1;
            let unchecked = r["counts"]["unchecked"].as_u64().unwrap() + 1;
            r["counts"]["passed"] = json!(passed);
            r["counts"]["unchecked"] = json!(unchecked);
            r["status"] = json!("failed");
        });
        assert!(record(dir.path(), &unchecked).is_err(), "{id}");
    }

    record(dir.path(), &bytes).unwrap();
    let history = load(dir.path()).unwrap();
    let view = projection(&history);
    assert_eq!(view["entries"], 2);
    assert_eq!(view["latest"]["counts"]["total"], 160);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 9);
    assert_eq!(view["observed"]["tier_code"]["repair_created"], 4);
    assert_eq!(view["observed"]["tier_code"]["loss_survivors"][0], 12);
    assert!(view["timeline"][0]["metrics"].get("tier_code").is_none());
}
