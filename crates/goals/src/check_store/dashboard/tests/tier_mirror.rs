use super::*;

#[test]
fn mirror_evidence_is_required_and_exact() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(12, &[], 1, 1)).unwrap();
    let bytes = report(13, &[], 1, 2);
    let forged = |change: &dyn Fn(&mut Value)| {
        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        change(&mut value);
        serde_json::to_vec(&value).unwrap()
    };
    assert!(record(dir.path(), &forged(&|r| r["tier_mirror"] = Value::Null)).is_err());
    assert!(
        record(
            dir.path(),
            &forged(&|r| r["tier_mirror"]["protect_written_bytes"] = json!(1))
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
                .find(|c| c["id"] == json!("tier.mirror_repair"))
                .unwrap()["status"] = json!("fail"))
        )
        .is_err()
    );
    record(dir.path(), &bytes).unwrap();
    let view = projection(&load(dir.path()).unwrap());
    assert_eq!(view["latest"]["counts"]["total"], 136);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 11);
    assert_eq!(view["observed"]["tier_mirror"]["refusals"], 5);
    assert!(view["timeline"][0]["metrics"].get("tier_mirror").is_none());
}
