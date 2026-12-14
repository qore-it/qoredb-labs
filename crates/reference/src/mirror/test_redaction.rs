use super::*;

#[test]
fn rejects_unsupported_formats_foreign_actors_branches_and_old_views() {
    let cluster = Cluster::new();
    let mut leader = cluster.leader(1);
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        Action::Fork { child: 1, owner: 1 },
        301,
    );
    let branch = view(&leader, 1, 1);
    commit(&mut leader, 1, branch, update(vec![put(1, 10, "red")]), 302);
    let first = view(&leader, 1, 1);
    let dir = cluster._dir.path().join("mirror-reject");
    assert!(Mirror::create(&dir, &leader, 1, &first, 3, &RuleCompression).is_err());
    assert!(Mirror::create(&dir, &leader, 2, &first, 1, &RuleCompression).is_err());
    let mut mirror = create(&dir, &leader, 1, &first, 1);

    assert!(mirror.point(&leader, 2, &first, 1, Select::Latest).is_err());
    let mut forged = first.clone();
    forged.cut.through += 1;
    assert!(
        mirror
            .point(&leader, 1, &forged, 1, Select::Latest)
            .is_err()
    );
    let root_now = view(&leader, 0, 0);
    assert!(
        mirror
            .advance(&leader, &root_now, &RuleCompression)
            .is_err()
    );

    let branch = view(&leader, 1, 1);
    commit(
        &mut leader,
        1,
        branch,
        update(vec![put(2, 11, "blue")]),
        303,
    );
    let second = view(&leader, 1, 1);
    mirror.advance(&leader, &second, &RuleCompression).unwrap();
    assert!(mirror.advance(&leader, &first, &RuleCompression).is_err());

    let root_now = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root_now,
        Action::Policy(qoredb::handoff::branches::Rule::Deny(1, true)),
        304,
    );
    let denied = view(&leader, 1, 1);
    assert!(
        mirror.advance(&leader, &second, &RuleCompression).is_err(),
        "re-advancing a recorded pin after a policy revision must refuse"
    );
    assert!(
        mirror.advance(&leader, &denied, &RuleCompression).is_err(),
        "policy revision revokes the materialization"
    );
    assert!(
        mirror
            .point(&leader, 1, &second, 1, Select::Latest)
            .is_err()
    );
    assert!(Mirror::open(&dir, &leader, 1).is_err());
    assert!(Mirror::open(&dir, &leader, 2).is_err());
    assert_eq!(leader.head().slot, 4);
}

#[test]
fn fresh_rebuild_uses_current_redaction_and_hides_pages() {
    let cluster = Cluster::new();
    let mut leader = cluster.leader(1);
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        Action::Fork { child: 1, owner: 1 },
        401,
    );
    let branch = view(&leader, 1, 1);
    commit(
        &mut leader,
        1,
        branch,
        update(vec![
            put(1, 10, "red green"),
            put(2, 11, "red blue"),
            put(3, 12, "plain"),
        ]),
        402,
    );
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        Action::Policy(qoredb::handoff::branches::Rule::Deny(2, true)),
        403,
    );
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        Action::Policy(qoredb::handoff::branches::Rule::Erase(1)),
        404,
    );
    let target = view(&leader, 1, 1);
    let dir = cluster._dir.path().join("mirror-redact");
    let mirror = create(&dir, &leader, 1, &target, 1);

    let denied = mirror
        .point(&leader, 1, &target, 2, Select::Latest)
        .unwrap();
    assert_eq!(denied.document.unwrap().edit, Edit::Denied);
    let erased = mirror
        .point(&leader, 1, &target, 1, Select::Latest)
        .unwrap();
    assert_eq!(erased.document.unwrap().edit, Edit::Erased);
    let plain = mirror
        .point(&leader, 1, &target, 3, Select::Latest)
        .unwrap();
    assert_eq!(
        plain.document.map(|doc| doc.edit),
        Some(Edit::Put("plain".into()))
    );
    for q in [
        query(Select::Latest, 0, 8, Some("red")),
        query(Select::All, 0, 8, Some("red")),
        query(Select::All, 0, 8, None),
    ] {
        compare_hits(&mirror, &leader, 1, &target, &q);
        assert!(
            !mirror
                .hits(&leader, 1, &target, &q)
                .unwrap()
                .iter()
                .any(|hit| hit.doc.key == 1 || hit.doc.key == 2),
            "redacted keys are never page-visible"
        );
    }
    compare_point(&mirror, &leader, 1, &target, 2, Select::Latest);
    mirror.verify(&leader).unwrap();
}
