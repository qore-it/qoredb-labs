use super::*;

#[test]
fn external_placement_extends_v9_without_losing_sealing_evidence() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(9, &[], 1, 1)).unwrap();
    let current = report(10, &[], 1, 2);
    for (field, value) in [
        ("first_through", json!(6)),
        ("parked_head", json!(12)),
        ("resumed_through", json!(9)),
        ("parked_locator_bytes", json!(0)),
        ("external_files", json!(3)),
        ("missing_rejections", json!(0)),
        ("restored_through", json!(3)),
        ("paused_through", json!(3)),
        ("parked_reused_bytes", json!(1)),
        ("binding_rejections", json!(0)),
    ] {
        let mut forged: Value = serde_json::from_slice(&current).unwrap();
        forged["tier"][field] = value;
        assert!(
            record(dir.path(), &serde_json::to_vec(&forged).unwrap()).is_err(),
            "{field}"
        );
    }
    let mut absent: Value = serde_json::from_slice(&current).unwrap();
    absent.as_object_mut().unwrap().remove("tier");
    assert!(record(dir.path(), &serde_json::to_vec(&absent).unwrap()).is_err());
    record(dir.path(), &current).unwrap();
    let view = projection(&load(dir.path()).unwrap());
    assert_eq!(view["entries"], 2);
    assert_eq!(view["latest"]["counts"]["total"], 109);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 9);
    assert_eq!(view["goals"][0]["current"]["total"], 35);
    assert!(view["timeline"][0]["metrics"].get("tier").is_none());
    assert_eq!(view["timeline"][0]["metrics"]["partition"]["through"], 12);
    assert_eq!(view["observed"]["tier"]["resumed_through"], 12);
    assert_eq!(view["observed"]["tier"]["restored_through"], 0);
    assert!(!serde_json::to_string(&view).unwrap().contains("private"));
}
