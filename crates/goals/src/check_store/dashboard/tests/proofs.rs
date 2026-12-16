use super::*;

fn forged(bytes: &[u8], change: &dyn Fn(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(bytes).unwrap();
    change(&mut value);
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn v19_shared_proof_evidence_is_required_exact_and_reloads() {
    assert_eq!(ids(18).len(), 177);
    assert_eq!(ids(19).len(), 188);
    let dir = tempdir().unwrap();
    record(dir.path(), &report(18, &[], 1, 1)).unwrap();
    let bytes = report(19, &[], 1, 2);
    assert!(record(dir.path(), &forged(&bytes, &|r| r["proofs"] = Value::Null)).is_err());
    assert!(
        record(
            dir.path(),
            &forged(&bytes, &|r| r["packing_plan"] = Value::Null)
        )
        .is_err()
    );
    for (path, value) in [
        (vec!["record_bytes"], json!(1)),
        (vec!["answers"], json!(2)),
        (vec!["refusals"], json!(1)),
        (vec!["damaged_refusals"], json!(0)),
        (vec!["fresh", "catalog_lookups"], json!(1)),
        (vec!["independent", "anchor_reads"], json!(1)),
        (vec!["dependent_shared", "catalog_lookups"], json!(2)),
        (vec!["dependent_shared", "reuses"], json!(0)),
        (vec!["dependent_unshared", "reuses"], json!(1)),
        (vec!["adaptive_shared", "anchor_bytes"], json!(1)),
        (vec!["repeated", "reuses"], json!(2)),
        (vec!["rebound", "catalog_lookups"], json!(2)),
        (vec!["whole", "frame_reads"], json!(1)),
        (vec!["local", "through"], json!(3)),
        (vec!["fresh", "store_id"], json!([4, 4, 4, 4])),
        (vec!["planned_lengths"], json!([1, 1, 1])),
        (vec!["adaptive_lengths"], json!([1, 1, 1])),
    ] {
        let bad = forged(&bytes, &|r| {
            let mut slot = &mut r["proofs"];
            for key in &path[..path.len() - 1] {
                slot = &mut slot[key];
            }
            slot[path[path.len() - 1]] = value.clone();
        });
        assert!(record(dir.path(), &bad).is_err(), "proofs {path:?}");
    }
    for id in [
        "proof.dependent",
        "proof.repeated",
        "proof.damage",
        "proof.audit",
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
    assert_eq!(view["latest"]["counts"]["total"], 188);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 11);
    assert_eq!(
        view["observed"]["proofs"]["dependent_shared"]["catalog_lookups"],
        crate::check_store::proofs::fixture()
            .dependent_shared
            .catalog_lookups
    );
    assert_eq!(
        view["observed"]["proofs"]["record_bytes"],
        crate::check_store::proofs::fixture().record_bytes
    );
    assert!(view["timeline"][0]["metrics"].get("proofs").is_none());
    assert!(!view.to_string().contains("private"));

    let older = tempdir().unwrap();
    record(older.path(), &report(18, &[], 1, 1)).unwrap();
    record(older.path(), &report(19, &[("proof.audit", "fail")], 1, 2)).unwrap();
    let view = projection(&load(older.path()).unwrap());
    assert_eq!(view["goals"][0]["failed"], json!(["proof.audit"]));
    assert!(view["observed"].get("proofs").is_none());

    let legacy = tempdir().unwrap();
    record(legacy.path(), &report(18, &[], 1, 1)).unwrap();
    let reloaded = load(legacy.path()).unwrap();
    assert_eq!(
        reloaded.entries[0].report_schema,
        "qoredb-goals/check-store-report/v18"
    );
    assert!(reloaded.entries[0].metrics.proofs.is_none());
}
