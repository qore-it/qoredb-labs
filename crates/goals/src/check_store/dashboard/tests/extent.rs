use super::*;
use qoredb_goals::canonical::sha256_hex;

#[test]
fn reflink_history_preserves_v23_and_rechecks_the_damaged_handback() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(23, &[], 1, 1)).unwrap();
    let first = std::fs::read(entry_path(temp.path(), 1)).unwrap();
    let raw = report(24, &[], 1, 2);
    let mut before: Value = serde_json::from_slice(&raw).unwrap();
    before.as_object_mut().unwrap().remove("reflink");
    assert!(record(temp.path(), &serde_json::to_vec(&before).unwrap()).is_err());
    for check in [
        "reflink.live",
        "reflink.offline",
        "extent.audit",
        "reflink.return",
    ] {
        assert!(
            record(temp.path(), &report(24, &[(check, "unchecked")], 1, 2)).is_err(),
            "{check}"
        );
    }
    record(temp.path(), &raw).unwrap();
    let history = load(temp.path()).unwrap();
    let view = projection(&history);
    assert_eq!(view["latest"]["counts"]["total"], 231);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 5);
    assert!(view["timeline"][0]["metrics"].get("reflink").is_none());
    assert_eq!(
        view["observed"]["reflink"]["returned"]["return_work"]["patched_pieces"],
        1
    );
    assert_eq!(std::fs::read(entry_path(temp.path(), 1)).unwrap(), first);
    let mut forged = history.entries[1].clone();
    drop(history);
    forged
        .metrics
        .reflink
        .as_mut()
        .unwrap()
        .returned
        .return_work
        .patched_bytes += 1;
    let bytes = serde_json::to_vec(&forged).unwrap();
    let old = entry_path(temp.path(), 2);
    let new = old.with_file_name(format!("000002-{}.json", sha256_hex(&bytes)));
    std::fs::write(new, bytes).unwrap();
    std::fs::remove_file(old).unwrap();
    let error = load(temp.path())
        .err()
        .expect("rehashed history was accepted");
    assert!(error.to_string().contains("reflink"), "{error}");
}

#[test]
fn extent_history_requires_the_shared_subject_and_every_derived_charge() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(22, &[], 1, 1)).unwrap();
    let first = std::fs::read(entry_path(temp.path(), 1)).unwrap();
    let bytes = report(23, &[], 1, 2);
    for path in [
        "/extent/healthy/passes",
        "/extent/counts/2",
        "/extent/parallel_workers/max_live_lanes",
        "/extent/parallel_workers/max_batch_bytes",
        "/extent/parallel_workers/units",
        "/extent/parallel_workers/turns",
        "/extent/restarted_workers/head",
        "/extent/held/external_bytes",
        "/extent/healthy/work/work_us",
        "/extent/layout/files",
        "/extent/legacy/durable",
        "/extent/repaired/work/members/0/repaired",
        "/extent/complete/return_work/route_bytes",
        "/extent/held/held_group",
        "/extent/parallel_workers/scrub_lanes",
        "/extent/restored/durable",
        "/extent/degraded_mask",
    ] {
        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        let field = value.pointer_mut(path).expect("required extent evidence");
        *field = match field.as_u64() {
            Some(number) => json!(number + 1),
            None => json!(!field.as_bool().unwrap()),
        };
        assert!(
            record(temp.path(), &serde_json::to_vec(&value).unwrap()).is_err(),
            "{path}"
        );
    }
    let missing = report(23, &[("extent.restore", "unchecked")], 1, 3);
    assert!(record(temp.path(), &missing).is_err());
    let no_evidence = {
        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        value.as_object_mut().unwrap().remove("extent");
        serde_json::to_vec(&value).unwrap()
    };
    assert!(record(temp.path(), &no_evidence).is_err());
    record(temp.path(), &bytes).unwrap();
    let history = load(temp.path()).unwrap();
    let view = projection(&history);
    assert_eq!(view["latest"]["counts"]["total"], 226);
    assert!(view["timeline"][0]["metrics"].get("extent").is_none());
    assert_eq!(view["observed"]["extent"]["width"], 5);
    assert_eq!(view["observed"]["extent"]["counts"][3], 1);
    assert_eq!(view["observed"]["extent"]["held"]["held_group"], 3);
    assert_eq!(view["observed"]["extent"]["complete"]["passes"], 1);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 9);
    assert_eq!(std::fs::read(entry_path(temp.path(), 1)).unwrap(), first);
}

#[test]
fn rehashing_a_forged_dashboard_cannot_bypass_extent_validation() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(23, &[], 1, 1)).unwrap();
    let mut entry = load(temp.path()).unwrap().entries[0].clone();
    entry.metrics.extent.as_mut().unwrap().healthy.passes = 7;
    let forged = serde_json::to_vec(&entry).unwrap();
    let old = entry_path(temp.path(), 1);
    let new = old.with_file_name(format!("000001-{}.json", sha256_hex(&forged)));
    std::fs::write(new, forged).unwrap();
    std::fs::remove_file(old).unwrap();
    let error = load(temp.path())
        .err()
        .expect("independent replay must reject changed evidence");
    assert!(error.to_string().contains("extent"), "{error}");
}

#[test]
fn a_v22_entry_still_loads_beside_the_grouped_one() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(22, &[], 1, 1)).unwrap();
    record(temp.path(), &report(23, &[], 1, 2)).unwrap();
    let history = load(temp.path()).unwrap();
    let view = projection(&history);
    assert_eq!(view["entries"], 2);
    assert_eq!(view["latest"]["counts"]["total"], 226);
    assert!(view["timeline"][0]["metrics"].get("extent").is_none());
    assert_eq!(view["observed"]["extent"]["layout"]["files"], 26);
}
