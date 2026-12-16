use super::*;
use qoredb_goals::canonical::sha256_hex;

#[test]
fn scrub_history_requires_the_shared_subject_and_every_documented_charge() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(21, &[], 1, 1)).unwrap();
    let first = std::fs::read(entry_path(temp.path(), 1)).unwrap();
    let bytes = report(22, &[], 1, 2);
    for path in [
        "/scrub/healthy/work/shard_bytes",
        "/scrub/healthy/passes",
        "/scrub/repaired/work/members/0/repaired",
        "/scrub/complete/return_work/route_bytes",
        "/scrub/held/held_group",
        "/scrub/idle/interval_ms",
        "/scrub/degraded_mask",
    ] {
        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        let field = value
            .pointer_mut(path)
            .expect("required numeric observation");
        *field = json!(field.as_u64().unwrap() + 1);
        assert!(
            record(temp.path(), &serde_json::to_vec(&value).unwrap()).is_err(),
            "{path}"
        );
    }
    let missing = report(22, &[("scrub.return", "unchecked")], 1, 3);
    assert!(record(temp.path(), &missing).is_err());
    let no_evidence = {
        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        value.as_object_mut().unwrap().remove("scrub");
        serde_json::to_vec(&value).unwrap()
    };
    assert!(record(temp.path(), &no_evidence).is_err());
    record(temp.path(), &bytes).unwrap();
    let history = load(temp.path()).unwrap();
    let view = projection(&history);
    assert_eq!(view["latest"]["counts"]["total"], 217);
    assert!(view["timeline"][0]["metrics"].get("scrub").is_none());
    assert_eq!(
        view["observed"]["scrub"]["held"]["work"]["scanned_ranges"],
        16
    );
    assert_eq!(view["observed"]["scrub"]["complete"]["passes"], 1);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 8);
    assert_eq!(std::fs::read(entry_path(temp.path(), 1)).unwrap(), first);
}

#[test]
fn rehashing_a_forged_dashboard_cannot_bypass_scrub_validation() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(22, &[], 1, 1)).unwrap();
    let mut entry = load(temp.path()).unwrap().entries[0].clone();
    entry.metrics.scrub.as_mut().unwrap().held.work.shard_bytes = 0;
    let forged = serde_json::to_vec(&entry).unwrap();
    let old = entry_path(temp.path(), 1);
    let new = old.with_file_name(format!("000001-{}.json", sha256_hex(&forged)));
    std::fs::write(new, forged).unwrap();
    std::fs::remove_file(old).unwrap();
    let error = load(temp.path())
        .err()
        .expect("independent replay must reject changed evidence");
    assert!(error.to_string().contains("scrub"), "{error}");
}
