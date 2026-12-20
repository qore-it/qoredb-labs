use super::oracle::Oracle;
use super::support::*;
use super::*;
use crate::VersionId;
use crate::quorum::indexed::native::Policy;

fn mode_of(early: bool, policy: Policy) -> Serving {
    if early {
        Serving::Stream(policy)
    } else {
        Serving::Native(policy)
    }
}

#[test]
fn revocation_and_overwrite_retire_stream_and_late_with_exact_history() {
    for policy in [Policy::Scan, Policy::Sixteen, Policy::Adaptive] {
        for early in [false, true] {
            for erase in [false, true] {
                check_revocation(policy, early, erase);
            }
            check_overwrite(policy, early);
        }
    }
}

fn check_revocation(policy: Policy, early: bool, erase: bool) {
    let d = Domain::new();
    let net = d.net(3, 7, 7, Some(mode_of(early, policy)));
    let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();
    let txs = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
    let batch = publish_checked(&mut l, &txs, 1);
    let mut o = Oracle::new();
    o.apply_outcomes(0, &txs, &batch.outcomes);
    flush(&net);
    let v8 = view_of(&l);
    let q = query("alpha", 0, 40);
    let page = rank_routed(&l, &net, 0, v8, q.clone(), 64);
    o.assert_hits(&page, &q);
    assert_eq!(audit_ok(&net, 0).len(), 1);

    let rule = if erase {
        Rule::Erase(10)
    } else {
        Rule::Deny(10, true)
    };
    let receipt = l
        .commit(&policy_command(view_of(&l), 900, rule.clone()))
        .unwrap();
    assert_eq!(receipt.sequence, 9);
    o.apply_policy(&rule);
    let o9 = o.clone();
    flush(&net);
    for member in 0..2 {
        assert_eq!(native_queries(&net, member), None, "retired at {member}");
        assert!(matches!(audit(&net, member), Err(Failure::Unavailable)));
        assert!(matches!(terminal(&net, member), Err(Failure::Unavailable)));
    }
    let v9 = view_of(&l);
    assert_eq!(v9.policy, 9);
    let h8 = at_cut(&l, 0, 0, 8);
    assert_eq!(h8.policy, 9);
    for view in [v9.clone(), h8.clone()] {
        for text in ["alpha", "beta", "gamma", "absent"] {
            let q = query(text, 0, 40);
            let page = read_page(&l, 0, view.clone(), q.clone(), None, 64).unwrap();
            o9.assert_hits(&page, &q);
            assert_eq!(native_queries(&net, 0), None);
        }
    }
    for view in [v9, h8] {
        let doc = point(&l, 0, view, 10, Select::Latest).unwrap().unwrap();
        assert_eq!(
            doc.id,
            VersionId {
                transaction: 1,
                ordinal: 0
            }
        );
        assert_eq!(doc.edit, if erase { Edit::Erased } else { Edit::Denied });
    }
    let mut tx = l.begin(0, 0, 901).unwrap();
    let denied = if erase {
        branches::Error::Erased
    } else {
        branches::Error::Forbidden
    };
    assert!(matches!(
        l.point(&mut tx, 10, Select::Latest),
        Err(Failure::Rejected(e)) if e == denied
    ));
}

fn check_overwrite(policy: Policy, early: bool) {
    let d = Domain::new();
    let net = d.net(3, 7, 7, Some(mode_of(early, policy)));
    let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();
    let first = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
    let batch = publish_checked(&mut l, &first, 1);
    let mut o = Oracle::new();
    o.apply_outcomes(0, &first, &batch.outcomes);
    let o8 = o.clone();
    flush(&net);
    let v8 = view_of(&l);
    let q = query("alpha", 0, 40);
    let page = rank_routed(&l, &net, 0, v8.clone(), q.clone(), 64);
    o8.assert_hits(&page, &q);

    let ids = [200u64, 201, 202, 203, 204, 205, 206, 207];
    let mut second = l.begin_group(0, 0, &ids).unwrap();
    second[0].put(10, 900, "overwrite omega").unwrap();
    for i in 1..8 {
        second[i]
            .put(20 + i as u8, 900 + i as i64, TEXTS[1][i])
            .unwrap();
    }
    let cut = l.prepare_cut(CutMode::InlineSeal, &second).unwrap();
    let batch = l.publish_cut(cut).unwrap();
    assert_eq!(
        batch
            .outcomes
            .iter()
            .map(|d| d.receipt.sequence)
            .collect::<Vec<_>>(),
        (9..=16).collect::<Vec<_>>()
    );
    assert!(
        batch
            .outcomes
            .iter()
            .all(|d| d.verdict == Verdict::Committed)
    );
    for member in 0..2 {
        assert_eq!(native_queries(&net, member), None);
        assert!(matches!(audit(&net, member), Err(Failure::Unavailable)));
    }
    o.apply_outcomes(0, &second, &batch.outcomes);
    let o16 = o.clone();
    flush(&net);
    let v16 = view_of(&l);
    for text in ["alpha", "omega", "gamma", "absent"] {
        let q = query(text, 0, 40);
        let page = read_page(&l, 0, v16.clone(), q.clone(), None, 64).unwrap();
        o16.assert_hits(&page, &q);
        assert_eq!(native_queries(&net, 0), None);
    }
    let now = point(&l, 0, v16.clone(), 10, Select::Latest)
        .unwrap()
        .unwrap();
    assert_eq!(now.edit, Edit::Put("overwrite omega".into()));
    assert_eq!(
        now.id,
        VersionId {
            transaction: 9,
            ordinal: 0
        }
    );
    assert_eq!(
        now.previous,
        Some(VersionId {
            transaction: 1,
            ordinal: 0
        })
    );
    let h8 = at_cut(&l, 0, 0, 8);
    let q = query("alpha", 0, 40);
    let page = read_page(&l, 0, h8.clone(), q.clone(), None, 64).unwrap();
    o8.assert_hits(&page, &q);
    assert_eq!(
        point(&l, 0, h8, 10, Select::Latest).unwrap(),
        o8.expected_point(10, Select::Latest)
    );
    let Answer::Feed(feed) = l.read(0, Read::Follow(v8, v16, 8)).unwrap() else {
        panic!("follow")
    };
    assert_eq!(feed.items, o16.expected_feed(8, 16));
    assert!(feed.items.iter().any(|d| {
        d.changes
            .iter()
            .any(|c| c.key == 10 && c.edit == Edit::Put("overwrite omega".into()))
    }));
}

#[test]
fn pending_offer_guard_change_retires_speculative_features() {
    for early in [false, true] {
        for rule in [Rule::Deny(10, true), Rule::Erase(10)] {
            let delete = matches!(rule, Rule::Erase(_));
            let d = Domain::new();
            let net = d.net(3, 7, 7, Some(mode_of(early, Policy::Adaptive)));
            let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();
            let first = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
            let batch = publish_checked(&mut l, &first, 1);
            let mut o = Oracle::new();
            o.apply_outcomes(0, &first, &batch.outcomes);
            flush(&net);
            let v8 = view_of(&l);
            let q = query("alpha", 0, 40);
            let page = rank_routed(&l, &net, 0, v8, q.clone(), 64);
            o.assert_hits(&page, &q);
            let selected = audit_ok(&net, 0);
            assert_eq!(selected.len(), 1);

            let later_txs = window(&l, [200, 201, 202, 203, 204, 205, 206, 207], 30, 1);
            let later = l.prepare_cut(CutMode::InlineSeal, &later_txs).unwrap();
            let offered = audit_ok(&net, 0);
            assert_eq!(offered.len(), 1);
            assert_eq!(offered[0].frame, selected[0].frame);
            let mut earlier = l.begin(0, 0, 39).unwrap();
            let receipt = l
                .commit(&policy_command(view_of(&l), 900, rule.clone()))
                .unwrap();
            assert_eq!(receipt.sequence, 9);
            o.apply_policy(&rule);
            flush(&net);
            for member in 0..2 {
                assert_eq!(native_queries(&net, member), None);
                assert!(matches!(audit(&net, member), Err(Failure::Unavailable)));
            }
            assert_eq!(l.publish_cut(later), Err(Failure::Stale));
            assert!(l.point(&mut earlier, 10, Select::Latest).is_err());
            let mut current = l.begin(0, 0, 43).unwrap();
            let denied = if delete {
                branches::Error::Erased
            } else {
                branches::Error::Forbidden
            };
            assert!(matches!(
                l.point(&mut current, 10, Select::Latest),
                Err(Failure::Rejected(e)) if e == denied
            ));
            let v9 = view_of(&l);
            for text in ["alpha", "omega", "absent"] {
                let q = query(text, 0, 40);
                let page = read_page(&l, 0, v9.clone(), q.clone(), None, 64).unwrap();
                o.assert_hits(&page, &q);
                assert_eq!(native_queries(&net, 0), None);
            }
        }
    }
}
