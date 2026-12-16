use super::*;

fn forged(bytes: &[u8], change: &dyn Fn(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(bytes).unwrap();
    change(&mut value);
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn v18_plan_evidence_is_required_exact_and_appended_to_history() {
    assert_eq!(ids(17).len(), 169);
    assert_eq!(ids(18).len(), 177);
    let dir = tempdir().unwrap();
    record(dir.path(), &report(17, &[], 1, 1)).unwrap();
    let bytes = report(18, &[], 1, 2);
    assert!(
        record(
            dir.path(),
            &forged(&bytes, &|r| r["packing_plan"] = Value::Null)
        )
        .is_err()
    );
    for (field, value) in [
        ("head", json!(1)),
        ("hot_rows", json!(1)),
        ("through", json!(1)),
        ("ranges", json!(0)),
        ("compact_stored", json!(1)),
        ("dense_stored", json!(1)),
        ("temporal_stored", json!(1)),
    ] {
        let bad = forged(&bytes, &|r| r["packing_plan"][field] = value.clone());
        assert!(record(dir.path(), &bad).is_err(), "plan {field}");
    }
    for (path, value) in [
        (vec!["first_gain"], json!(1)),
        (vec!["last_gain"], json!(1)),
        (vec!["answers"], json!(2)),
        (vec!["audits"], json!(5)),
        (vec!["refusals"], json!(1)),
        (vec!["planned_middle_spans"], json!(1)),
        (vec!["adaptive_middle_spans"], json!(2)),
        (vec!["adaptive_last_spans"], json!(1)),
        (vec!["recovered_layout"], json!(false)),
        (vec!["adaptive", "observations"], json!(15)),
        (vec!["adaptive", "candidate_reads"], json!(0)),
        (vec!["adaptive", "selected_reads"], json!(16)),
        (vec!["adaptive", "capacity"], json!(0)),
        (vec!["planned", "capacity"], json!(4096)),
        (vec!["cold", "observations"], json!(16)),
        (vec!["disabled", "through"], json!(0)),
        (vec!["temporal_lengths"], json!([1, 1, 1])),
        (vec!["adaptive_lengths"], json!([1, 1, 1])),
        (vec!["planned_lengths"], json!([1, 1, 1])),
        (vec!["cold_lengths"], json!([1, 1, 1])),
    ] {
        let bad = forged(&bytes, &|r| {
            let mut slot = &mut r["packing_plan"];
            for key in &path[..path.len() - 1] {
                slot = &mut slot[key];
            }
            slot[path[path.len() - 1]] = value.clone();
        });
        assert!(record(dir.path(), &bad).is_err(), "plan {path:?}");
    }
    for id in [
        "packing.plan_control",
        "packing.planned",
        "packing.adaptive",
        "packing.plan_audit",
    ] {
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
    assert_eq!(view["latest"]["counts"]["total"], 177);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 8);
    assert_eq!(
        view["observed"]["packing_plan"]["first_gain"],
        crate::check_store::packing_plan::fixture().first_gain
    );
    assert_eq!(
        view["observed"]["packing_plan"]["adaptive"]["capacity"],
        4_096
    );
    assert!(view["timeline"][0]["metrics"].get("packing_plan").is_none());

    let older = tempdir().unwrap();
    record(older.path(), &report(17, &[], 1, 1)).unwrap();
    record(
        older.path(),
        &report(18, &[("packing.plan_audit", "fail")], 1, 2),
    )
    .unwrap();
    let view = projection(&load(older.path()).unwrap());
    assert_eq!(view["goals"][0]["failed"], json!(["packing.plan_audit"]));
    assert!(view["observed"].get("packing_plan").is_none());
}
