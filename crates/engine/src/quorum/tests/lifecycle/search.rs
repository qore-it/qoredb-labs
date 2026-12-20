use super::*;
use branches::Rule;

fn commit_writes<N: Network>(
    l: &mut Leader<N>,
    oracle: &mut Oracle,
    actor: u32,
    branch: u32,
    id: u64,
    writes: Vec<Write>,
) -> Receipt {
    let base = view_as(l, actor, branch);
    let cmd = update_command(actor, base, id, writes.clone());
    let receipt = l.commit(&cmd).unwrap();
    oracle.apply(branch, receipt.sequence, id, &writes);
    receipt
}

#[test]
fn frontier_search_matches_documents_across_mixed_updates_and_ordinary_reopen() {
    let d = Domain::new();
    let net = d.net(3, 7, 7, false);
    let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();
    let mut oracle = Oracle::new();
    let r1 = commit_writes(
        &mut l,
        &mut oracle,
        0,
        0,
        1,
        vec![
            put_write(1, 1, "alpha alpha"),
            put_write(2, 2, "alpha beta"),
            put_write(9, 3, "beta gamma"),
            put_write(17, 4, "alpha delta gamma"),
            put_write(34, 5, "gamma gamma"),
            put_write(130, 6, "blue alpha"),
        ],
    );
    assert_eq!(r1.sequence, 1);
    let o1 = oracle.clone();
    check_search(&l, 0, view_of(&l), query("alpha", 0, 200), &oracle);
    check_search(&l, 0, view_of(&l), query("beta", 0, 200), &oracle);
    check_search(&l, 0, view_of(&l), query("absent", 0, 200), &oracle);
    assert!(
        hits(&l, 0, view_of(&l), query("alpha", 0, 200), 64)
            .unwrap()
            .items
            .iter()
            .all(|h| h.score.is_some())
    );
    flush(&net);
    for peer in net.peers.iter() {
        peer.lock().unwrap().enable_search_frontier().unwrap();
    }

    let r2 = commit_writes(
        &mut l,
        &mut oracle,
        0,
        0,
        2,
        vec![
            put_write(1, 2, "alpha gamma gamma"),
            put_write(18, 3, "frontier token alpha"),
        ],
    );
    assert_eq!(r2.sequence, 2);
    let o2 = oracle.clone();
    let r3 = commit_writes(
        &mut l,
        &mut oracle,
        0,
        0,
        3,
        vec![
            put_write(2, 3, "omega"),
            put_write(34, 4, "beta beta beta"),
            put_write(40, 5, "frontier beta"),
        ],
    );
    assert_eq!(r3.sequence, 3);
    let o3 = oracle.clone();
    let current = view_of(&l);
    for text in ["alpha", "beta", "gamma", "frontier", "absent"] {
        check_search(&l, 0, current.clone(), query(text, 0, 200), &oracle);
    }
    let p1 = at_cut(&l, 0, 0, 1);
    check_search(&l, 0, p1.clone(), query("alpha", 0, 200), &o1);
    check_search(&l, 0, p1.clone(), query("frontier", 0, 200), &o1);
    let p2 = at_cut(&l, 0, 0, 2);
    check_search(&l, 0, p2, query("frontier", 0, 200), &o2);
    assert_eq!(
        hits(&l, 0, current.clone(), query("frontier", 0, 200), 64)
            .unwrap()
            .items
            .len(),
        2
    );
    flush(&net);

    let mut forged = view_of(&l);
    forged.cut.checkpoint += 1;
    assert_eq!(
        hits(&l, 0, forged, query("alpha", 0, 200), 64),
        Err(Failure::Rejected(branches::Error::Stale))
    );
    let mut forged = view_of(&l);
    forged.cut.commitment = "00".repeat(32);
    assert_eq!(
        hits(&l, 0, forged, query("alpha", 0, 200), 64),
        Err(Failure::Rejected(branches::Error::Stale))
    );
    assert_eq!(
        l.read(0, Read::At(0, 4)),
        Err(Failure::Rejected(branches::Error::Stale))
    );
    check_feed(&l, 0, view_of(&l), &oracle);
    drop(l);
    drop(net);

    let reopened = d.reopen(3);
    let l = Leader::elect(d.cfg, 2, reopened).unwrap();
    assert_eq!(l.head().slot, 3);
    let current = view_of(&l);
    for text in ["alpha", "beta", "gamma", "frontier", "absent"] {
        check_search(&l, 0, current.clone(), query(text, 0, 200), &oracle);
    }
    let p1 = at_cut(&l, 0, 0, 1);
    check_search(&l, 0, p1.clone(), query("alpha", 0, 200), &o1);
    check_search(&l, 0, p1.clone(), query("frontier", 0, 200), &o1);
    let p2 = at_cut(&l, 0, 0, 2);
    check_search(&l, 0, p2, query("frontier", 0, 200), &o2);
    let p3 = at_cut(&l, 0, 0, 3);
    check_search(&l, 0, p3, query("frontier", 0, 200), &o3);
    let frontier = hits(&l, 0, current.clone(), query("frontier", 0, 200), 64).unwrap();
    assert_eq!(frontier.items.len(), 2);
    assert!(frontier.items.iter().all(|h| h.score.is_some()));
    let missing = hits(&l, 0, current.clone(), query("absent", 0, 200), 64).unwrap();
    assert!(missing.items.is_empty());
    let Answer::Point(old1) = l.read(0, Read::Point(p1, 1, Select::Latest)).unwrap() else {
        panic!("old point")
    };
    assert_eq!(old1.document.unwrap().edit, Edit::Put("alpha alpha".into()));
    let Answer::Point(now1) = l
        .read(0, Read::Point(current.clone(), 1, Select::Latest))
        .unwrap()
    else {
        panic!("current point")
    };
    assert_eq!(
        now1.document.unwrap().edit,
        Edit::Put("alpha gamma gamma".into())
    );
    let Answer::Point(old_omega) = l
        .read(0, Read::Point(at_cut(&l, 0, 0, 2), 2, Select::Latest))
        .unwrap()
    else {
        panic!("old omega")
    };
    assert_eq!(
        old_omega.document.unwrap().edit,
        Edit::Put("alpha beta".into())
    );
    let Answer::Point(now_omega) = l
        .read(0, Read::Point(current.clone(), 2, Select::Latest))
        .unwrap()
    else {
        panic!("current omega")
    };
    assert_eq!(now_omega.document.unwrap().edit, Edit::Put("omega".into()));
    check_feed(&l, 0, current, &oracle);
}

#[test]
fn policy_denial_and_erasure_hide_frontier_search_and_redact_history() {
    for erase in [false, true] {
        let rule = if erase {
            Rule::Erase(2)
        } else {
            Rule::Deny(2, true)
        };
        let denied_error = if erase {
            branches::Error::Erased
        } else {
            branches::Error::Forbidden
        };
        let redacted = if erase { Edit::Erased } else { Edit::Denied };
        let d = Domain::new();
        let net = d.net(3, 7, 7, true);
        let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();
        const TEXTS: [&str; 8] = [
            "alpha",
            "alpha beta alpha",
            "beta",
            "gamma alpha",
            "alpha beta",
            "delta",
            "epsilon alpha",
            "gamma beta",
        ];
        let txs = make_window(&l, [100, 101, 102, 103, 104, 105, 106, 107], |i, t| {
            t.put(1 + i as u8, 10 + i as i64, TEXTS[i]).unwrap();
        });
        let cut = l.prepare_cut(CutMode::InlineSeal, &txs).unwrap();
        let batch = l.publish_cut(cut).unwrap();
        assert!(
            batch
                .outcomes
                .iter()
                .all(|d| d.verdict == Verdict::Committed)
        );
        let mut oracle = Oracle::new();
        oracle.apply_outcomes(0, &txs, &batch.outcomes);
        flush(&net);
        let old_view = view_of(&l);
        assert_eq!(old_view.policy, 0);
        check_search(&l, 0, old_view.clone(), query("alpha", 0, 200), &oracle);
        check_search(&l, 0, old_view.clone(), query("absent", 0, 200), &oracle);
        let Answer::Point(original) = l
            .read(0, Read::Point(old_view.clone(), 2, Select::Latest))
            .unwrap()
        else {
            panic!("original point")
        };
        assert_eq!(
            original.document.unwrap().edit,
            Edit::Put("alpha beta alpha".into())
        );

        let policy = policy_command(view_of(&l), 200, rule.clone());
        let receipt = l.commit(&policy).unwrap();
        assert_eq!(receipt.sequence, 9);
        oracle.apply_policy(&rule);
        let redacted_o8 = oracle.clone();
        flush(&net);
        let new_view = view_of(&l);
        assert_eq!(new_view.policy, 9);
        assert_eq!(
            hits(&l, 0, old_view.clone(), query("alpha", 0, 200), 64),
            Err(Failure::Rejected(branches::Error::Stale))
        );
        assert_eq!(
            l.read(0, Read::Point(old_view.clone(), 1, Select::Latest)),
            Err(Failure::Rejected(branches::Error::Stale))
        );
        assert_eq!(
            l.read(0, Read::Feed(old_view.clone(), None, 32)),
            Err(Failure::Rejected(branches::Error::Stale))
        );
        for text in ["alpha", "beta", "absent"] {
            check_search(&l, 0, new_view.clone(), query(text, 0, 200), &oracle);
        }
        let cut8 = at_cut(&l, 0, 0, 8);
        assert_eq!(cut8.policy, 9);
        for text in ["alpha", "beta", "absent"] {
            check_search(&l, 0, cut8.clone(), query(text, 0, 200), &redacted_o8);
        }
        let alpha = hits(&l, 0, new_view.clone(), query("alpha", 0, 200), 64).unwrap();
        assert!(!alpha.items.iter().any(|h| h.doc.key == 2));
        assert!(alpha.items.iter().all(|h| h.score.is_some()));
        let old_alpha = hits(&l, 0, cut8.clone(), query("alpha", 0, 200), 64).unwrap();
        assert!(!old_alpha.items.iter().any(|h| h.doc.key == 2));
        for view in [new_view.clone(), cut8.clone()] {
            let Answer::Point(p) = l.read(0, Read::Point(view, 2, Select::Latest)).unwrap() else {
                panic!("redacted point")
            };
            let doc = p.document.unwrap();
            assert_eq!(doc.id.transaction, 2);
            assert_eq!(doc.edit, redacted);
        }
        let mut tx = l.begin(0, 0, 300).unwrap();
        assert_eq!(
            l.point(&mut tx, 2, Select::Latest),
            Err(Failure::Rejected(denied_error))
        );
        let blocked = update_command(0, new_view.clone(), 400, vec![put_write(2, 7, "rewrite")]);
        assert_eq!(l.commit(&blocked), Err(Failure::Rejected(denied_error)));
        let update = commit_writes(
            &mut l,
            &mut oracle,
            0,
            0,
            401,
            vec![put_write(4, 8, "post alpha"), put_write(9, 9, "post beta")],
        );
        assert_eq!(update.sequence, 10);
        flush(&net);
        for text in ["alpha", "beta", "absent"] {
            check_search(&l, 0, view_of(&l), query(text, 0, 200), &oracle);
        }
        check_feed(&l, 0, view_of(&l), &oracle);
        drop(l);
        drop(net);

        let reopened = d.reopen(3);
        let l = Leader::elect(d.cfg, 2, reopened).unwrap();
        assert_eq!(l.head().slot, 10);
        let current = view_of(&l);
        assert_eq!(current.policy, 9);
        for text in ["alpha", "beta", "absent"] {
            check_search(&l, 0, current.clone(), query(text, 0, 200), &oracle);
        }
        let cut8 = at_cut(&l, 0, 0, 8);
        for text in ["alpha", "beta", "absent"] {
            check_search(&l, 0, cut8.clone(), query(text, 0, 200), &redacted_o8);
        }
        assert_eq!(
            hits(&l, 0, old_view, query("alpha", 0, 200), 64),
            Err(Failure::Rejected(branches::Error::Stale))
        );
        let Answer::Point(p) = l
            .read(0, Read::Point(cut8.clone(), 2, Select::Latest))
            .unwrap()
        else {
            panic!("redacted history")
        };
        assert_eq!(p.document.unwrap().edit, redacted);
        let Answer::Point(old4) = l.read(0, Read::Point(cut8, 4, Select::Latest)).unwrap() else {
            panic!("old key 4")
        };
        assert_eq!(old4.document.unwrap().edit, Edit::Put("gamma alpha".into()));
        let Answer::Point(now4) = l
            .read(0, Read::Point(current.clone(), 4, Select::Latest))
            .unwrap()
        else {
            panic!("current key 4")
        };
        assert_eq!(now4.document.unwrap().edit, Edit::Put("post alpha".into()));
        check_feed(&l, 0, current, &oracle);
    }
}

#[test]
fn branch_keeps_frontier_search_private_and_exact_across_reopen() {
    let d = Domain::new();
    let net = d.net(3, 7, 7, true);
    let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();
    let mut parent = Oracle::new();
    let r1 = commit_writes(
        &mut l,
        &mut parent,
        0,
        0,
        1,
        vec![
            put_write(1, 1, "red alpha"),
            put_write(2, 2, "blue alpha"),
            put_write(3, 3, "green beta"),
            put_write(4, 4, "alpha beta"),
            put_write(17, 5, "blue gamma"),
        ],
    );
    assert_eq!(r1.sequence, 1);
    let inherited = parent.clone();
    let fork = l.commit(&fork_command(view_of(&l), 2, 1, 1)).unwrap();
    assert_eq!(fork.sequence, 2);
    let r3 = commit_writes(
        &mut l,
        &mut parent,
        0,
        0,
        3,
        vec![
            put_write(2, 6, "red parent"),
            put_write(20, 7, "blue parent only"),
        ],
    );
    assert_eq!(r3.sequence, 3);
    let mut child = inherited.clone();
    let r4 = commit_writes(
        &mut l,
        &mut child,
        1,
        1,
        4,
        vec![
            put_write(2, 8, "blue child private"),
            put_write(21, 9, "green child only"),
        ],
    );
    assert_eq!(r4.sequence, 4);
    flush(&net);
    let parent_view = view_as(&l, 0, 0);
    let child_view = view_as(&l, 1, 1);
    for text in ["blue", "alpha", "green", "child", "absent"] {
        check_search(&l, 0, parent_view.clone(), query(text, 0, 200), &parent);
    }
    for text in ["blue", "alpha", "green", "parent", "child", "absent"] {
        check_search(&l, 1, child_view.clone(), query(text, 0, 200), &child);
    }
    assert_eq!(
        hits(&l, 0, child_view.clone(), query("blue", 0, 200), 64),
        Err(Failure::Rejected(branches::Error::Forbidden))
    );
    assert_eq!(
        hits(&l, 1, parent_view.clone(), query("blue", 0, 200), 64),
        Err(Failure::Rejected(branches::Error::Forbidden))
    );
    let parent_at2 = at_cut(&l, 0, 0, 2);
    let child_at2 = at_cut(&l, 1, 1, 2);
    check_search(&l, 0, parent_at2.clone(), query("blue", 0, 200), &inherited);
    check_search(&l, 0, parent_at2, query("child", 0, 200), &inherited);
    check_search(&l, 1, child_at2.clone(), query("blue", 0, 200), &inherited);
    check_search(&l, 1, child_at2.clone(), query("child", 0, 200), &inherited);
    assert_eq!(
        l.read(1, Read::At(1, 5)),
        Err(Failure::Rejected(branches::Error::Stale))
    );
    check_feed(&l, 0, parent_view.clone(), &parent);
    check_feed(&l, 1, child_view.clone(), &child);
    drop(l);
    drop(net);

    let reopened = d.reopen(3);
    let l = Leader::elect(d.cfg, 2, reopened).unwrap();
    assert_eq!(l.head().slot, 4);
    let parent_view = view_as(&l, 0, 0);
    let child_view = view_as(&l, 1, 1);
    for text in ["blue", "alpha", "green", "child", "absent"] {
        check_search(&l, 0, parent_view.clone(), query(text, 0, 200), &parent);
    }
    for text in ["blue", "alpha", "green", "parent", "child", "absent"] {
        check_search(&l, 1, child_view.clone(), query(text, 0, 200), &child);
    }
    assert_eq!(
        hits(&l, 0, child_view.clone(), query("blue", 0, 200), 64),
        Err(Failure::Rejected(branches::Error::Forbidden))
    );
    let reply = hits(&l, 1, child_view.clone(), query("blue", 0, 200), 64).unwrap();
    assert!(reply.items.iter().all(|h| h.score.is_some()));
    let Answer::Point(p) = l
        .read(1, Read::Point(child_view.clone(), 2, Select::Latest))
        .unwrap()
    else {
        panic!("child point")
    };
    assert_eq!(
        p.document.unwrap().edit,
        Edit::Put("blue child private".into())
    );
    let Answer::Point(p) = l
        .read(0, Read::Point(parent_view.clone(), 2, Select::Latest))
        .unwrap()
    else {
        panic!("parent point")
    };
    assert_eq!(p.document.unwrap().edit, Edit::Put("red parent".into()));
    let child_at2 = at_cut(&l, 1, 1, 2);
    check_search(&l, 1, child_at2.clone(), query("blue", 0, 200), &inherited);
    check_search(&l, 1, child_at2, query("child", 0, 200), &inherited);
    check_feed(&l, 0, parent_view, &parent);
    check_feed(&l, 1, child_view, &child);
}
