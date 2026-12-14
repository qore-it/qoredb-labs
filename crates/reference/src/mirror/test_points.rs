use super::*;
use crate::mirror::SPLIT_AFTER;

#[test]
fn format_one_serves_exact_points_pages_and_verifies() {
    assert_eq!(SPLIT_AFTER, 12);
    let cluster = Cluster::new();
    let mut leader = cluster.leader(1);
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        update(vec![
            put(1, 10, "red apple"),
            put(2, 11, "red red ash"),
            put(3, 12, "blue"),
            put(6, 13, "red tie"),
            put(7, 14, "red tie"),
        ]),
        101,
    );
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        Action::Fork { child: 1, owner: 1 },
        102,
    );
    let branch = view(&leader, 1, 1);
    commit(
        &mut leader,
        1,
        branch,
        update(vec![
            put(1, 20, "red green"),
            (2, 21, Edit::Delete("gone".into())),
            put(4, 22, "red berry"),
        ]),
        103,
    );
    let branch = view(&leader, 1, 1);
    commit(
        &mut leader,
        1,
        branch,
        update(vec![put(1, 5, "blue green")]),
        104,
    );
    let target = view(&leader, 1, 1);

    let dir = cluster._dir.path().join("mirror-one");
    let mirror = create(&dir, &leader, 1, &target, 1);
    assert_eq!(mirror.len(), 3, "fork and leaves are not deliveries");
    assert_eq!(mirror.format(), 1);
    assert!(!mirror.is_empty());
    assert_eq!(mirror.view(), &target);

    for key in [1u8, 2, 3, 4, 5, 6, 7] {
        compare_point(&mirror, &leader, 1, &target, key, Select::Latest);
        compare_point(&mirror, &leader, 1, &target, key, Select::Oldest);
        compare_point(&mirror, &leader, 1, &target, key, Select::Effective(15));
        compare_point(&mirror, &leader, 1, &target, key, Select::Effective(25));
    }
    let latest = native_point(&leader, 1, &target, 1, Select::Latest).unwrap();
    compare_point(&mirror, &leader, 1, &target, 1, Select::Exact(latest.id));

    let exact = Select::Exact(latest.id);
    for q in [
        query(Select::Latest, 0, 8, Some("red")),
        query(Select::All, 0, 8, Some("red")),
        query(Select::All, 0, 8, None),
        query(Select::Oldest, 0, 8, Some("red")),
        query(Select::Effective(15), 0, 8, Some("red")),
        query(exact, 0, 8, None),
        query(Select::Latest, 0, 8, Some("zebra")),
        query(Select::Latest, 5, 6, Some("red")),
        query(Select::All, 0, 2, None),
    ] {
        compare_hits(&mirror, &leader, 1, &target, &q);
    }

    mirror.verify(&leader).unwrap();
    let stats = mirror.stats().unwrap();
    assert_eq!(stats["deliveries"], 3);
    assert!(stats["frame_bytes"].as_u64().unwrap() > 0);
    assert!(stats["opens"].as_u64().unwrap() > 0);
    assert!(stats["read_bytes"].as_u64().unwrap() > 0);
    assert!(stats["writes"].as_u64().unwrap() >= 5);
    assert!(stats["audited"].as_u64().unwrap() >= 3);
    assert_eq!(stats["format"], 1);
}

#[test]
fn absent_keys_and_failed_reads_are_not_absence_answers() {
    let cluster = Cluster::new();
    let mut leader = cluster.leader(1);
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        Action::Fork { child: 1, owner: 1 },
        701,
    );
    let target = view(&leader, 1, 1);
    let dir = cluster._dir.path().join("mirror-empty");
    let mirror = create(&dir, &leader, 1, &target, 1);
    assert!(mirror.is_empty());
    compare_point(&mirror, &leader, 1, &target, 7, Select::Latest);
    compare_hits(
        &mirror,
        &leader,
        1,
        &target,
        &query(Select::Latest, 0, 8, Some("red")),
    );
    mirror.verify(&leader).unwrap();
    assert_eq!(mirror.stats().unwrap()["deliveries"].as_u64().unwrap(), 0);

    drop(mirror);
    drop(leader);
    let leader = cluster.leader(2);
    let mirror = Mirror::open(&dir, &leader, 1).unwrap();
    assert!(mirror.is_empty());
    compare_point(&mirror, &leader, 1, &target, 7, Select::Latest);
    mirror.verify(&leader).unwrap();
}
