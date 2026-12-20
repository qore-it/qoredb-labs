use super::oracle::Oracle;
use super::support::*;
use super::*;
use crate::quorum::indexed::native::Policy;

#[test]
fn all_policies_serve_stream_and_late_across_skewed_repeated_terms() {
    for policy in [Policy::Scan, Policy::Sixteen, Policy::Adaptive] {
        for early in [false, true] {
            let mode = if early {
                Serving::Stream(policy)
            } else {
                Serving::Native(policy)
            };
            check_serving(mode, policy);
        }
    }
}

fn check_serving(mode: Serving, policy: Policy) {
    let d = Domain::new();
    let net = d.net(3, 7, 7, Some(mode));
    assert_eq!(native_queries(&net, 0), Some(0));
    assert_eq!(native_queries(&net, 1), Some(0));
    assert_eq!(native_queries(&net, 2), None);
    assert!(matches!(audit(&net, 0), Err(Failure::Stale)));
    assert!(matches!(audit(&net, 1), Err(Failure::Stale)));
    let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();
    let mut oracle = Oracle::new();
    let mut snaps = Vec::new();
    let mut all_txs = Vec::new();
    let mut batches = Vec::new();
    let mut head = 0u64;

    for tag in 0..3 {
        let ids: [u64; 8] = std::array::from_fn(|i| 100 * (tag as u64 + 1) + i as u64);
        let base = 10 + (tag as u8) * 20;
        let mut txs = l.begin_group(0, 0, &ids).unwrap();
        for (i, tx) in txs.iter_mut().enumerate() {
            if tag == 1 && i == 0 {
                let p = l.point(tx, 10, Select::Latest).unwrap();
                assert_eq!(p.document.unwrap().key, 10);
            }
            tx.put(
                base + i as u8,
                100 * (tag as i64 + 1) + i as i64,
                TEXTS[tag][i],
            )
            .unwrap();
        }
        let cut = l.prepare_cut(CutMode::InlineSeal, &txs).unwrap();
        if tag == 0 {
            assert!(matches!(audit(&net, 0), Err(Failure::Stale)));
            assert!(matches!(audit(&net, 1), Err(Failure::Stale)));
        } else {
            assert_eq!(audit_ok(&net, 0).len(), tag, "offer is not exported");
            assert_eq!(audit_ok(&net, 1).len(), tag, "offer is not exported");
        }
        let batch = l.publish_cut(cut).unwrap();
        head += 8;
        assert_eq!(
            batch
                .outcomes
                .iter()
                .map(|d| d.receipt.sequence)
                .collect::<Vec<_>>(),
            (head - 7..=head).collect::<Vec<_>>()
        );
        assert!(
            batch
                .outcomes
                .iter()
                .all(|d| d.verdict == Verdict::Committed)
        );
        oracle.apply_outcomes(0, &txs, &batch.outcomes);
        snaps.push(oracle.clone());
        all_txs.push(txs);
        batches.push(batch.outcomes);
        flush(&net);
        let view = view_of(&l);
        assert_eq!(view.cut.through, head);
        for member in 0..2 {
            let audits = audit_ok(&net, member);
            assert_eq!(audits.len(), tag + 1);
            let last = audits.last().unwrap();
            assert_eq!(last.through, head);
            assert_eq!(last.member, member as u8);
            assert_eq!(last.policy, policy.code());
            assert_eq!(last.early, mode == Serving::Stream(policy));
            assert!(last.frame.starts_with(b"Q71R"));
        }
        for text in ["alpha", "beta", "absent"] {
            let q = query(text, 0, 40);
            let page = rank_routed(&l, &net, 0, view.clone(), q.clone(), 64);
            snaps[tag].assert_hits(&page, &q);
        }
        if tag == 0 {
            for text in ["alpha alpha", "beta beta"] {
                let q = query(text, 0, 40);
                let page = rank_routed(&l, &net, 0, view.clone(), q.clone(), 64);
                snaps[tag].assert_hits(&page, &q);
            }
        }
        for (idx, old) in snaps[..tag].iter().enumerate() {
            let through = (idx as u64 + 1) * 8;
            let historical = at_cut(&l, 0, 0, through);
            let before = counts(&net);
            for text in ["alpha", "beta", "absent"] {
                let q = query(text, 0, 40);
                let page = read_page(&l, 0, historical.clone(), q.clone(), None, 64).unwrap();
                old.assert_hits(&page, &q);
            }
            assert_eq!(counts(&net), before, "historical cuts stay ordinary");
        }
    }

    let v24 = view_of(&l);
    let v16 = at_cut(&l, 0, 0, 16);
    let v8 = at_cut(&l, 0, 0, 8);
    let o24 = snaps[2].clone();
    let route_counts = counts(&net);
    for (key, select) in [
        (10u8, Select::Latest),
        (10, Select::Effective(99)),
        (10, Select::Effective(150)),
        (30, Select::Latest),
        (30, Select::Effective(250)),
        (50, Select::Latest),
        (250, Select::Latest),
    ] {
        assert_eq!(
            point(&l, 0, v24.clone(), key, select).unwrap(),
            o24.expected_point(key, select)
        );
    }
    assert_eq!(point(&l, 0, v8.clone(), 30, Select::Latest).unwrap(), None);
    assert_eq!(
        point(&l, 0, v8.clone(), 10, Select::Latest).unwrap(),
        snaps[0].expected_point(10, Select::Latest)
    );
    assert_eq!(counts(&net), route_counts);
    let Answer::Feed(feed) = l
        .read(0, Read::Follow(v16.clone(), v24.clone(), 8))
        .unwrap()
    else {
        panic!("follow")
    };
    assert!(feed.next.is_none());
    assert_eq!(feed.items, o24.expected_feed(16, 24));
    let Answer::Feed(short) = l
        .read(0, Read::Follow(v16.clone(), v24.clone(), 3))
        .unwrap()
    else {
        panic!("short follow")
    };
    assert_eq!(short.items, o24.expected_feed(16, 19));
    assert!(short.next.is_some());
    let Answer::Feed(old) = l.read(0, Read::Follow(v8.clone(), v16.clone(), 8)).unwrap() else {
        panic!("old follow")
    };
    assert_eq!(old.items, snaps[1].expected_feed(8, 16));
    assert_eq!(counts(&net), route_counts);

    let votes_before = net.peers[0].lock().unwrap().snapshot().unwrap().work.votes;
    for (txs, expected) in all_txs.iter().zip(&batches) {
        for (chunk, want) in txs.chunks(4).zip(expected.chunks(4)) {
            let got = l.certify(Mode::Ordered, chunk).unwrap();
            assert_eq!(got.reused, vec![true; chunk.len()]);
            assert_eq!(got.outcomes.as_slice(), want);
        }
    }
    assert_eq!(l.head().slot, 24);
    assert_eq!(counts(&net), route_counts);
    assert_eq!(
        net.peers[0].lock().unwrap().snapshot().unwrap().work.votes,
        votes_before
    );

    let q = query("alpha", 0, 40);
    assert_eq!(
        l.read(3, Read::Page(v24.clone(), q.clone(), None, 64)),
        Err(Failure::Rejected(branches::Error::Forbidden))
    );
    let mut forged = v24.clone();
    forged.cut.commitment = "00".repeat(32);
    assert_eq!(
        l.read(0, Read::Page(forged, q.clone(), None, 64)),
        Err(Failure::Rejected(branches::Error::Stale))
    );
    let mut forged = v24;
    forged.policy += 1;
    assert_eq!(
        l.read(0, Read::Page(forged, q, None, 64)),
        Err(Failure::Rejected(branches::Error::Stale))
    );
    assert_eq!(counts(&net), route_counts);
}

#[test]
fn new_term_retires_overlay_and_old_leader_has_no_authority() {
    for policy in [Policy::Scan, Policy::Sixteen, Policy::Adaptive] {
        for early in [false, true] {
            let mode = if early {
                Serving::Stream(policy)
            } else {
                Serving::Native(policy)
            };
            let d = Domain::new();
            let net = d.net(3, 7, 7, Some(mode));
            let mut old = Leader::elect(d.cfg, 1, net.clone()).unwrap();
            let mut oracle = Oracle::new();
            let first = window(&old, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
            let batch = publish_checked(&mut old, &first, 1);
            oracle.apply_outcomes(0, &first, &batch.outcomes);
            flush(&net);
            let v8 = view_of(&old);
            let q = query("alpha", 0, 40);
            let page = rank_routed(&old, &net, 0, v8.clone(), q.clone(), 64);
            oracle.assert_hits(&page, &q);
            assert_eq!(audit_ok(&net, 0).len(), 1);

            let next_net = TestNet {
                peers: net.peers.clone(),
                mask: 3,
                accept: 7,
                learn: 7,
            };
            let mut next = Leader::elect(d.cfg, 2, next_net).unwrap();
            assert!(old.read(0, Read::View(0, None)).is_err());
            for member in 0..2 {
                assert_eq!(native_queries(&net, member), None, "term retires {member}");
                assert!(matches!(audit(&net, member), Err(Failure::Unavailable)));
                assert!(matches!(terminal(&net, member), Err(Failure::Unavailable)));
            }
            {
                let mut r = net.peers[0].lock().unwrap();
                assert!(r.enable_online_index(mode).is_err());
            }
            let before = [native_queries(&net, 0), native_queries(&net, 1)];
            let q = query("alpha", 0, 40);
            let page = read_page(&next, 0, v8.clone(), q.clone(), None, 64).unwrap();
            oracle.assert_hits(&page, &q);
            assert_eq!([native_queries(&net, 0), native_queries(&net, 1)], before);
            let second = window(&next, [200, 201, 202, 203, 204, 205, 206, 207], 30, 1);
            let batch = publish_checked(&mut next, &second, 9);
            oracle.apply_outcomes(0, &second, &batch.outcomes);
            let v16 = view_of(&next);
            let q = query("beta", 0, 40);
            let page = read_page(&next, 0, v16, q.clone(), None, 64).unwrap();
            oracle.assert_hits(&page, &q);
            assert_eq!(native_queries(&net, 0), None);
        }
    }
}
