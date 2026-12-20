use super::support::*;
use super::*;

#[test]
fn overwrite_retires_native_and_materialized_control_is_exact() {
    fixture(|cfg, net, _| {
        setup(&net, indexed::native::Policy::Adaptive);
        let net = TestNet { mask: 3, ..net };
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let g1 = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
        let b1 = publish_checked(&mut l, &g1, 1);
        let mut o = Oracle::new();
        o.apply_outcomes(0, &g1, &b1.outcomes);
        let o8 = o.clone();
        flush(&net);
        let v8 = view_of(&l);
        let q = query("alpha", 0, 40);
        let page = rank_routed(&l, &net, 0, v8.clone(), q.clone(), 64);
        o8.assert_hits(&page, &q);
        assert!(native_queries(&net, 0).unwrap() >= 1);

        let g2 = make_window(&l, [200, 201, 202, 203, 204, 205, 206, 207], |i, tx| {
            if i == 0 {
                tx.put(10, 900, "overwrite omega").unwrap();
            } else {
                tx.put(20 + i as u8, 900 + i as i64, WINDOW_TEXTS[1][i])
                    .unwrap();
            }
        });
        let cut2 = l.prepare_cut(CutMode::InlineSeal, &g2).unwrap();
        let b2 = l.publish_cut(cut2).unwrap();
        assert_eq!(
            b2.outcomes
                .iter()
                .map(|d| d.receipt.sequence)
                .collect::<Vec<_>>(),
            (9..=16).collect::<Vec<_>>()
        );
        assert!(b2.outcomes.iter().all(|d| d.verdict == Verdict::Committed));
        assert_eq!(native_queries(&net, 0), None);
        assert_eq!(native_queries(&net, 1), None);
        assert_eq!(native_queries(&net, 2), None);
        o.apply_outcomes(0, &g2, &b2.outcomes);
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
    })
}

#[test]
fn policy_denial_and_erasure_retire_native_and_redact_exact_history() {
    for erase in [false, true] {
        let rule = if erase {
            Rule::Erase(10)
        } else {
            Rule::Deny(10, true)
        };
        let redacted = if erase { Edit::Erased } else { Edit::Denied };
        let denied_error = if erase {
            branches::Error::Erased
        } else {
            branches::Error::Forbidden
        };
        fixture(|cfg, net, _| {
            setup(&net, indexed::native::Policy::Adaptive);
            let net = TestNet { mask: 3, ..net };
            let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
            let g1 = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
            let b1 = publish_checked(&mut l, &g1, 1);
            let mut o = Oracle::new();
            o.apply_outcomes(0, &g1, &b1.outcomes);
            flush(&net);
            let v8 = view_of(&l);
            let q = query("alpha", 0, 40);
            let page = rank_routed(&l, &net, 0, v8, q.clone(), 64);
            o.assert_hits(&page, &q);
            assert!(native_queries(&net, 0).unwrap() >= 1);

            let receipt = l
                .commit(&policy_command(view_of(&l), 900, rule.clone()))
                .unwrap();
            assert_eq!(receipt.sequence, 9);
            o.apply_policy(&rule);
            let o9 = o.clone();
            flush(&net);
            assert_eq!(native_queries(&net, 0), None);
            assert_eq!(native_queries(&net, 1), None);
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
                assert_eq!(doc.edit, redacted);
            }
            let mut tx = l.begin(0, 0, 901).unwrap();
            assert!(matches!(
                l.point(&mut tx, 10, Select::Latest),
                Err(Failure::Rejected(e)) if e == denied_error
            ));
        });
    }
}

#[test]
fn lost_learning_never_serves_provisional_and_recovers_exactly() {
    for learn in [0u8, 1] {
        fixture(|cfg, net, _| {
            setup(&net, indexed::native::Policy::Adaptive);
            let failed = TestNet {
                mask: 3,
                accept: 3,
                learn,
                ..net.clone()
            };
            let mut l = Leader::elect(cfg, 1, failed).unwrap();
            let g1 = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
            let cut = l.prepare_cut(CutMode::InlineSeal, &g1).unwrap();
            assert_eq!(l.publish_cut(cut), Err(Failure::Unknown), "learn={learn}");
            assert_eq!(l.read(0, Read::View(0, None)), Err(Failure::Unknown));
            assert_eq!(native_queries(&net, 0), Some(0));
            assert_eq!(native_queries(&net, 1), Some(0));

            let mut recovered = Leader::elect(
                cfg,
                2,
                TestNet {
                    mask: 5,
                    ..net.clone()
                },
            )
            .unwrap_or_else(|e| panic!("learn={learn} recovery: {e:?}"));
            assert_eq!(recovered.head().slot, 8);
            assert_eq!(native_queries(&net, 0), None);
            let mut outcomes = Vec::new();
            for chunk in g1.chunks(4) {
                let batch = recovered.certify(Mode::Ordered, chunk).unwrap();
                assert_eq!(batch.reused, vec![true; chunk.len()]);
                outcomes.extend(batch.outcomes);
            }
            assert_eq!(outcomes.len(), 8);
            assert!(outcomes.iter().all(|d| d.verdict == Verdict::Committed));
            assert_eq!(
                outcomes
                    .iter()
                    .map(|d| d.receipt.sequence)
                    .collect::<Vec<_>>(),
                (1..=8).collect::<Vec<_>>()
            );
            let mut o = Oracle::new();
            o.apply_outcomes(0, &g1, &outcomes);
            let v = view_of(&recovered);
            for text in ["alpha", "beta", "gamma", "absent"] {
                let q = query(text, 0, 40);
                let page = read_page(&recovered, 0, v.clone(), q.clone(), None, 64).unwrap();
                o.assert_hits(&page, &q);
                assert_eq!(native_queries(&net, 0), None);
            }
        });
    }
}
