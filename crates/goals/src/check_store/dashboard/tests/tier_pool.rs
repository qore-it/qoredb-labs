use super::*;

#[test]
fn pool_evidence_is_required_and_exact() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(13, &[], 1, 1)).unwrap();
    let bytes = report(14, &[], 1, 2);
    let forged = |change: &dyn Fn(&mut Value)| {
        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        change(&mut value);
        serde_json::to_vec(&value).unwrap()
    };
    assert!(record(dir.path(), &forged(&|r| r["tier_pool"] = Value::Null)).is_err());
    assert!(
        record(
            dir.path(),
            &forged(&|r| r["tier_pool"]["read_verified"] = json!(2))
        )
        .is_err()
    );
    assert!(
        record(
            dir.path(),
            &forged(&|r| r["tier_pool"]["external_bytes"] = json!(10_239))
        )
        .is_err()
    );
    assert!(
        record(
            dir.path(),
            &forged(&|r| r["checks"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|c| c["id"] == json!("tier.pool_recovery"))
                .unwrap()["status"] = json!("fail"))
        )
        .is_err()
    );
    record(dir.path(), &bytes).unwrap();
    let view = projection(&load(dir.path()).unwrap());
    assert_eq!(view["latest"]["counts"]["total"], 142);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 6);
    assert_eq!(view["observed"]["tier_pool"]["read_failovers"], 1);
    assert!(view["timeline"][0]["metrics"].get("tier_pool").is_none());
}
