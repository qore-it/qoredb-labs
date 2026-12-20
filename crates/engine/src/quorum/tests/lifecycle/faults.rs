use super::*;

#[test]
fn frontier_opt_in_requires_a_complete_replica() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("detached");
    let cfg = bootstrap(&root, Design::Detached, [0, 1, 2]).unwrap();
    let mut detached = Replica::open(&root.join("0"), cfg, 0).unwrap();
    assert!(detached.enable_search_frontier().is_err());

    let d = Domain::new();
    let mut complete = d.open(0);
    complete.enable_search_frontier().unwrap();
}

#[test]
fn unavailable_document_dependency_fails_instead_of_reporting_absence() {
    let d = Domain::new();
    let net = d.net(3, 7, 7, true);
    let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();
    let mut oracle = Oracle::new();
    let lane_a = make_window(&l, [100, 101, 102, 103, 104, 105, 106, 107], |i, t| {
        let text = format!("lane alpha item {i}");
        t.put(10 + i as u8, 10 + i as i64, &text).unwrap();
    });
    let cut = l.prepare_cut(CutMode::InlineSeal, &lane_a).unwrap();
    let first = l.publish_cut(cut).unwrap();
    assert!(
        first
            .outcomes
            .iter()
            .all(|d| d.verdict == Verdict::Committed)
    );
    oracle.apply_outcomes(0, &lane_a, &first.outcomes);
    flush(&net);

    let lane_b = make_window(&l, [200, 201, 202, 203, 204, 205, 206, 207], |i, t| {
        let text = format!("lane beta item {i}");
        t.put(128 + i as u8, 20 + i as i64, &text).unwrap();
    });
    let cut = l.prepare_cut(CutMode::InlineSeal, &lane_b).unwrap();
    let second = l.publish_cut(cut).unwrap();
    assert_eq!(
        second
            .outcomes
            .iter()
            .map(|d| d.receipt.sequence)
            .collect::<Vec<_>>(),
        (9..=16).collect::<Vec<_>>()
    );
    assert!(
        second
            .outcomes
            .iter()
            .all(|d| d.verdict == Verdict::Committed)
    );
    oracle.apply_outcomes(0, &lane_b, &second.outcomes);
    flush(&net);
    let current = view_of(&l);
    check_search(&l, 0, current.clone(), query("alpha", 0, 200), &oracle);
    check_search(&l, 0, current.clone(), query("beta", 0, 200), &oracle);
    check_search(&l, 0, current.clone(), query("absent", 0, 200), &oracle);
    drop(l);
    drop(net);

    for id in [0u8, 1] {
        let path = d.member(id).join("data/a");
        let mut store = crate::Store::open_without_full_repair(
            &path,
            crate::StoreOptions {
                cache_bytes: 1024 * 1024,
            },
        )
        .unwrap();
        let cut = store.pin(None).unwrap();
        let page = store
            .range(cut, None, crate::PageLimits::default())
            .unwrap();
        assert!(page.next.is_none(), "one bounded page of owner entities");
        let mutations: Vec<_> = page
            .items
            .into_iter()
            .filter(|v| {
                v.entity != crate::handoff::owner::EPOCH_ENTITY && !v.operation.is_deleted()
            })
            .map(|v| crate::Mutation {
                entity: v.entity,
                event_time: None,
                operation: crate::Operation::Delete {
                    reason: "unavailable".into(),
                },
            })
            .collect();
        assert!(!mutations.is_empty(), "lane A must hold document fragments");
        store
            .commit(&crate::CommitRequest {
                request_id: "lifecycle/unavailable-document".into(),
                mutations,
            })
            .unwrap();
    }

    let reopened = d.reopen(3);
    let l = Leader::elect(d.cfg, 2, reopened).unwrap();
    assert_eq!(l.head().slot, 16);
    let view = view_of(&l);
    let error = hits(&l, 0, view.clone(), query("alpha", 0, 200), 64).unwrap_err();
    assert!(
        matches!(error, Failure::Rejected(branches::Error::Storage(_))),
        "matching query must fail, not miss: {error:?}"
    );
    let error = hits(&l, 0, view, query("absent", 0, 200), 64).unwrap_err();
    assert!(
        matches!(error, Failure::Rejected(branches::Error::Storage(_))),
        "absence query must fail, not report false absence: {error:?}"
    );
}
