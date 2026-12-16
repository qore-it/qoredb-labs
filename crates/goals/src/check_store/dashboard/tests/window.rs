use super::*;
use qoredb_goals::canonical::sha256_hex;

#[test]
fn window_history_requires_the_routed_fixture_and_all_four_replay_pages() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(20, &[], 1, 1)).unwrap();
    let first = std::fs::read(entry_path(temp.path(), 1)).unwrap();
    let bytes = report(21, &[], 1, 2);
    for path in [
        "/window/online_checked/0",
        "/window/window_checked/2",
        "/window/replay_bytes/1",
        "/window/window_layout/mask_bytes/8",
        "/window/window/preview_bytes",
        "/window/online/max_backlog",
        "/window/restarted/decisions",
    ] {
        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        let field = value.pointer_mut(path).unwrap();
        *field = json!(field.as_u64().unwrap() + 1);
        assert!(
            record(temp.path(), &serde_json::to_vec(&value).unwrap()).is_err(),
            "{path}"
        );
    }
    let missing = report(21, &[("placement.audit", "unchecked")], 1, 3);
    assert!(record(temp.path(), &missing).is_err());
    record(temp.path(), &bytes).unwrap();
    let history = load(temp.path()).unwrap();
    let view = projection(&history);
    assert_eq!(view["latest"]["counts"]["total"], 209);
    assert!(view["timeline"][0]["metrics"].get("window").is_none());
    assert_eq!(
        view["observed"]["window"]["window_checked"],
        json!([0, 0, 4, 16])
    );
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 11);
    assert_eq!(std::fs::read(entry_path(temp.path(), 1)).unwrap(), first);
}

#[test]
fn rehashing_a_forged_dashboard_cannot_bypass_window_validation() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(21, &[], 1, 1)).unwrap();
    let mut entry = load(temp.path()).unwrap().entries[0].clone();
    entry.metrics.window.as_mut().unwrap().window.preview_ranges = 0;
    let forged = serde_json::to_vec(&entry).unwrap();
    let old = entry_path(temp.path(), 1);
    let new = old.with_file_name(format!("000001-{}.json", sha256_hex(&forged)));
    std::fs::write(new, forged).unwrap();
    std::fs::remove_file(old).unwrap();
    let error = load(temp.path())
        .err()
        .expect("independent replay must reject changed evidence");
    assert!(error.to_string().contains("window"), "{error}");
}
