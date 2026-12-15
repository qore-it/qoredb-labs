use super::*;

fn forged(bytes: &[u8], change: &dyn Fn(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(bytes).unwrap();
    change(&mut value);
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn v17_packing_evidence_is_required_exact_and_appended_to_history() {
    assert_eq!(ids(16).len(), 160);
    assert_eq!(ids(17).len(), 169);
    let dir = tempdir().unwrap();
    record(dir.path(), &report(16, &[], 1, 1)).unwrap();
    let bytes = report(17, &[], 1, 2);
    assert!(record(dir.path(), &forged(&bytes, &|r| r["packing"] = Value::Null)).is_err());
    for (field, value) in [
        ("rows", json!(3)),
        ("head", json!(13)),
        ("ranges", json!(1)),
        ("control_frames", json!(11)),
        ("independent_frames", json!(11)),
        ("temporal_frames", json!(7)),
        ("temporal_records", json!(5)),
        ("control_stored", json!(19_176)),
        ("independent_stored", json!(13_306)),
        ("independent_input", json!(25_965)),
        ("independent_output", json!(19_177)),
        ("temporal_input", json!(25_963)),
        ("temporal_output", json!(13_307)),
        ("anchor_bytes", json!(9_583)),
        ("anchor_stored", json!(u64::MAX)),
        ("anchor_spans", json!(3)),
        ("unchanged", json!(1)),
        ("batches", json!(1)),
        ("answers", json!(24)),
        ("independent_answers", json!(24)),
        ("temporal_answers", json!(24)),
        ("replay_checks", json!(11)),
        ("reopened_batches", json!(1)),
        ("reopened_records", json!(1)),
        ("reopened_stored", json!(13_307)),
        ("disabled_stored", json!(13_307)),
        ("disabled_layout", json!(false)),
        ("restored_stored", json!(13_305)),
        ("restored_layout", json!(false)),
        ("refusals", json!(2)),
    ] {
        let bad = forged(&bytes, &|r| r["packing"][field] = value.clone());
        assert!(record(dir.path(), &bad).is_err(), "packing {field}");
    }
    for id in ["packing.independent", "packing.winners", "packing.audit"] {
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
    assert_eq!(view["latest"]["counts"]["total"], 169);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 9);
    assert_eq!(view["observed"]["packing"]["temporal_records"], 6);
    assert_eq!(view["observed"]["packing"]["anchor_stored"], 9_584);
    assert!(view["timeline"][0]["metrics"].get("packing").is_none());

    let older = tempdir().unwrap();
    record(older.path(), &report(16, &[], 1, 1)).unwrap();
    record(
        older.path(),
        &report(17, &[("packing.audit", "fail")], 1, 2),
    )
    .unwrap();
    let view = projection(&load(older.path()).unwrap());
    assert_eq!(view["goals"][0]["failed"], json!(["packing.audit"]));
    assert!(view["observed"].get("packing").is_none());
}
