use super::*;

#[test]
fn incremental_advance_reopens_and_serves_recorded_pins() {
    let cluster = Cluster::new();
    let mut leader = cluster.leader(1);
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        update(vec![put(9, 10, "parent red")]),
        201,
    );
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        Action::Fork { child: 1, owner: 1 },
        202,
    );
    let branch = view(&leader, 1, 1);
    commit(
        &mut leader,
        1,
        branch,
        update(vec![put(1, 10, "red one"), put(2, 11, "blue two")]),
        203,
    );
    let first = view(&leader, 1, 1);

    let dir = cluster._dir.path().join("mirror-two");
    let mut mirror = create(&dir, &leader, 1, &first, 1);

    let branch = view(&leader, 1, 1);
    commit(
        &mut leader,
        1,
        branch,
        update(vec![put(2, 12, "red two")]),
        204,
    );
    let second = view(&leader, 1, 1);
    mirror.advance(&leader, &second, &RuleCompression).unwrap();
    assert_eq!(mirror.len(), 3);
    for view in [&first, &second] {
        compare_point(&mirror, &leader, 1, view, 1, Select::Latest);
        compare_point(&mirror, &leader, 1, view, 2, Select::Latest);
        compare_point(&mirror, &leader, 1, view, 2, Select::Oldest);
        compare_hits(
            &mirror,
            &leader,
            1,
            view,
            &query(Select::Latest, 0, 8, Some("red")),
        );
    }
    assert!(mirror.advance(&leader, &first, &RuleCompression).is_err());
    mirror.verify(&leader).unwrap();

    // A later publication on an unreachable ancestor slot advances the global
    // pin without adding a branch-one delivery.
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        update(vec![put(9, 14, "parent later")]),
        206,
    );
    let skipped = view(&leader, 1, 1);
    mirror.advance(&leader, &skipped, &RuleCompression).unwrap();
    assert_eq!(mirror.len(), 3, "unreachable ancestor is not coverage");
    assert_eq!(mirror.view(), &skipped);
    compare_point(&mirror, &leader, 1, &skipped, 9, Select::Latest);
    compare_hits(
        &mirror,
        &leader,
        1,
        &skipped,
        &query(Select::Latest, 0, 8, Some("red")),
    );
    mirror.verify(&leader).unwrap();

    drop(mirror);
    drop(leader);
    let mut leader = cluster.leader(2);
    let branch = view(&leader, 1, 1);
    commit(
        &mut leader,
        1,
        branch,
        update(vec![put(3, 13, "green three")]),
        205,
    );
    let third = view(&leader, 1, 1);
    let mut mirror = Mirror::open(&dir, &leader, 1).unwrap();
    assert_eq!(mirror.len(), 3);
    let stats = mirror.stats().unwrap();
    assert!(
        stats["packs"].as_u64().unwrap() >= 1,
        "maintenance counters survive reopen"
    );
    assert!(stats["moves"].as_u64().unwrap() >= 1);
    assert!(stats["audited"].as_u64().unwrap() > 0);
    compare_point(&mirror, &leader, 1, &second, 2, Select::Latest);
    mirror.advance(&leader, &third, &RuleCompression).unwrap();
    assert_eq!(mirror.len(), 4);
    compare_point(&mirror, &leader, 1, &third, 3, Select::Latest);
    compare_hits(&mirror, &leader, 1, &third, &query(Select::All, 0, 8, None));
    mirror.verify(&leader).unwrap();
}
