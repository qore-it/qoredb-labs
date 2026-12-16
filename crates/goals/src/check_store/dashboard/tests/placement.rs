use super::*;

fn forged(bytes: &[u8], change: &dyn Fn(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(bytes).unwrap();
    change(&mut value);
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn v20_coded_placement_evidence_is_required_exact_and_reloads() {
    assert_eq!(ids(19).len(), 188);
    assert_eq!(ids(20).len(), 198);
    let dir = tempdir().unwrap();
    record(dir.path(), &report(19, &[], 1, 1)).unwrap();
    let bytes = report(20, &[], 1, 2);
    assert!(
        record(
            dir.path(),
            &forged(&bytes, &|r| r["placement"] = Value::Null)
        )
        .is_err()
    );
    for (path, value) in [
        (vec!["ranges"], json!(15)),
        (vec!["partial"], json!(12)),
        (vec!["answers"], json!(15)),
        (vec!["degraded_answers"], json!(0)),
        (vec!["prefix_answers"], json!(16)),
        (vec!["names"], json!(15)),
        (vec!["statuses"], json!(5)),
        (vec!["refusals"], json!(2)),
        (vec!["conflicts"], json!(0)),
        (vec!["objects", "0", "length"], json!(1)),
        (vec!["control", "mode"], json!("cycle")),
        (vec!["control", "marker_bytes"], json!(108)),
        (vec!["control", "durable"], json!(true)),
        (vec!["control", "bucket_bytes", "0"], json!(1)),
        (vec!["cycle", "bucket_bytes", "0"], json!(0)),
        (vec!["cycle", "slot_bytes", "1"], json!(1)),
        (vec!["cycle", "peak_link_bytes"], json!(1)),
        (vec!["cycle", "marker_bytes"], json!(0)),
        (vec!["balanced", "bucket_bytes", "0"], json!(0)),
        (vec!["inherited", "mode"], json!("digest")),
        (vec!["prefix", "external_through"], json!(16)),
        (vec!["grown", "store_id"], json!([4, 4, 4, 4])),
    ] {
        let bad = forged(&bytes, &|r| {
            let mut slot = &mut r["placement"];
            for key in &path[..path.len() - 1] {
                slot = match key.parse::<usize>() {
                    Ok(index) => &mut slot[index],
                    Err(_) => &mut slot[key],
                };
            }
            let last = path[path.len() - 1];
            match last.parse::<usize>() {
                Ok(index) => slot[index] = value.clone(),
                Err(_) => slot[last] = value.clone(),
            }
        });
        assert!(record(dir.path(), &bad).is_err(), "placement {path:?}");
    }
    for id in [
        "placement.cycle",
        "placement.balanced",
        "placement.marker",
        "placement.partial",
        "placement.audit",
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
            let untested = r["counts"]["unchecked"].as_u64().unwrap() + 1;
            r["counts"]["passed"] = json!(passed);
            r["counts"]["unchecked"] = json!(untested);
            r["status"] = json!("failed");
        });
        assert!(record(dir.path(), &unchecked).is_err(), "{id}");
    }

    record(dir.path(), &bytes).unwrap();
    let history = load(dir.path()).unwrap();
    let view = projection(&history);
    assert_eq!(view["entries"], 2);
    assert_eq!(view["latest"]["counts"]["total"], 198);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 10);
    assert_eq!(
        view["observed"]["placement"]["cycle"]["peak_link_bytes"],
        crate::check_store::placement::fixture()
            .cycle
            .peak_link_bytes
    );
    assert_eq!(
        view["observed"]["placement"]["control"]["bucket_bytes"],
        json!([0, 0, 0, 0, 0, 0, 0, 0])
    );
    assert!(view["timeline"][0]["metrics"].get("placement").is_none());
    assert!(!view.to_string().contains("private"));

    let legacy = tempdir().unwrap();
    record(legacy.path(), &report(19, &[], 1, 1)).unwrap();
    let reloaded = load(legacy.path()).unwrap();
    assert!(reloaded.entries[0].metrics.placement.is_none());
    assert_eq!(
        reloaded.entries[0].report_schema,
        "qoredb-goals/check-store-report/v19"
    );
}
