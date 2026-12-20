use super::support::*;
use super::*;

#[test]
fn adaptive_native_routes_three_windows_with_exact_control_fallback() {
    fixture(|cfg, net, _| {
        setup(&net, indexed::native::Policy::Adaptive);
        assert_eq!(native_queries(&net, 0), Some(0));
        assert_eq!(native_queries(&net, 1), Some(0));
        assert_eq!(native_queries(&net, 2), None);
        let net = TestNet { mask: 3, ..net };
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let v0 = view_of(&l);
        let before = counts(&net);
        let empty = read_page(&l, 0, v0.clone(), query("alpha", 0, 40), None, 64).unwrap();
        assert!(empty.items.is_empty() && empty.next.is_none());
        assert_eq!(
            counts(&net),
            before,
            "no native route before a selected window"
        );

        let g1 = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
        let b1 = publish_checked(&mut l, &g1, 1);
        let mut o = Oracle::new();
        o.apply_outcomes(0, &g1, &b1.outcomes);
        let o8 = o.clone();
        assert_eq!(counts(&net), [0, 0], "publishing does not run a rank query");
        let v8 = view_of(&l);

        for text in ["alpha", "beta", "gamma", "absent"] {
            let q = query(text, 0, 40);
            let page = rank_routed(&l, &net, 0, v8.clone(), q.clone(), 64);
            o8.assert_hits(&page, &q);
        }
        for text in ["alpha beta", "beta gamma", "alpha alpha"] {
            let q = query(text, 0, 40);
            let page = rank_routed(&l, &net, 0, v8.clone(), q.clone(), 64);
            o8.assert_hits(&page, &q);
        }
        let q = query("alpha", 11, 15);
        let page = rank_routed(&l, &net, 0, v8.clone(), q.clone(), 64);
        o8.assert_hits(&page, &q);

        let before1 = native_queries(&net, 1).unwrap();
        let q = query("alpha beta", 0, 40);
        let Value::Answer(Answer::Hits(page)) = member_read(
            cfg,
            &net,
            1,
            1,
            l.head(),
            0,
            Read::Page(v8.clone(), q.clone(), None, 64),
        )
        .unwrap() else {
            panic!("member one hits")
        };
        assert_eq!(native_queries(&net, 1), Some(before1 + 1));
        o8.assert_hits(&page, &q);

        let rank_counts = counts(&net);
        assert_eq!(
            point(&l, 0, v8.clone(), 10, Select::Latest).unwrap(),
            o8.expected_point(10, Select::Latest)
        );
        assert_eq!(
            point(&l, 0, v8.clone(), 10, Select::Effective(99)).unwrap(),
            None
        );
        assert_eq!(
            point(&l, 0, v8.clone(), 10, Select::Effective(100)).unwrap(),
            o8.expected_point(10, Select::Effective(100))
        );
        assert_eq!(point(&l, 0, v8.clone(), 99, Select::Latest).unwrap(), None);
        assert_eq!(point(&l, 0, v0.clone(), 10, Select::Latest).unwrap(), None);
        assert_eq!(counts(&net), rank_counts);
        let Answer::Feed(feed) = l.read(0, Read::Follow(v0.clone(), v8.clone(), 8)).unwrap() else {
            panic!("follow")
        };
        assert!(feed.next.is_none());
        assert_eq!(feed.items, o8.expected_feed(0, 8));
        let Answer::Feed(short) = l.read(0, Read::Follow(v0.clone(), v8.clone(), 3)).unwrap()
        else {
            panic!("short follow")
        };
        assert_eq!(short.items, o8.expected_feed(0, 3));
        assert!(short.next.is_some());
        assert_eq!(
            counts(&net),
            rank_counts,
            "point and follow are not rank calls"
        );

        let q = query("alpha", 0, 40);
        assert_eq!(
            l.read(3, Read::Page(v8.clone(), q.clone(), None, 64)),
            Err(Failure::Rejected(branches::Error::Forbidden))
        );
        let mut forged = v8.clone();
        forged.cut.commitment = "00".repeat(32);
        assert_eq!(
            l.read(0, Read::Page(forged, q.clone(), None, 64)),
            Err(Failure::Rejected(branches::Error::Stale))
        );
        let mut forged = v8.clone();
        forged.policy += 1;
        assert_eq!(
            l.read(0, Read::Page(forged, q, None, 64)),
            Err(Failure::Rejected(branches::Error::Stale))
        );
        assert_eq!(
            counts(&net),
            rank_counts,
            "denied or forged view not served"
        );

        flush(&net);
        assert!(native_queries(&net, 0).unwrap() > 0);

        let g2 = window(&l, [200, 201, 202, 203, 204, 205, 206, 207], 20, 1);
        let b2 = publish_checked(&mut l, &g2, 9);
        o.apply_outcomes(0, &g2, &b2.outcomes);
        let o16 = o.clone();
        let v16 = view_of(&l);
        for text in ["alpha", "beta", "gamma", "epsilon", "absent"] {
            let q = query(text, 0, 40);
            let page = rank_routed(&l, &net, 0, v16.clone(), q.clone(), 64);
            o16.assert_hits(&page, &q);
        }
        for text in ["alpha beta gamma", "epsilon beta", "gamma gamma"] {
            let q = query(text, 0, 40);
            let page = rank_routed(&l, &net, 0, v16.clone(), q.clone(), 64);
            o16.assert_hits(&page, &q);
        }

        let h8 = at_cut(&l, 0, 0, 8);
        let before_hist = counts(&net);
        let q = query("alpha", 0, 40);
        let page = read_page(&l, 0, h8.clone(), q.clone(), None, 64).unwrap();
        assert_eq!(counts(&net), before_hist);
        o8.assert_hits(&page, &q);
        assert_eq!(point(&l, 0, h8.clone(), 20, Select::Latest).unwrap(), None);
        assert_eq!(
            point(&l, 0, v16.clone(), 20, Select::Latest).unwrap(),
            o16.expected_point(20, Select::Latest)
        );
        let Answer::Feed(old_feed) = l.read(0, Read::Follow(v0.clone(), v8.clone(), 8)).unwrap()
        else {
            panic!("old follow")
        };
        assert_eq!(old_feed.items, o8.expected_feed(0, 8));
        let Answer::Feed(new_feed) = l.read(0, Read::Follow(v8.clone(), v16.clone(), 8)).unwrap()
        else {
            panic!("new follow")
        };
        assert_eq!(new_feed.items, o16.expected_feed(8, 16));
        assert_eq!(
            counts(&net),
            before_hist,
            "historical follow stays ordinary"
        );

        let q = query("alpha", 0, 40);
        let expected = o16.expected(&q);
        assert!(expected.len() > 2);
        let before_page = counts(&net);
        let mut items = Vec::new();
        let mut cursor = None;
        let mut pages = 0;
        loop {
            let page = read_page(&l, 0, v16.clone(), q.clone(), cursor, 2).unwrap();
            assert_eq!(counts(&net), before_page, "over-limit page is not native");
            let Page {
                items: batch, next, ..
            } = page;
            if pages == 0 {
                assert!(next.is_some(), "first over-limit page keeps cursor");
            }
            items.extend(batch);
            pages += 1;
            cursor = next;
            if cursor.is_none() {
                break;
            }
            assert!(pages < 10);
        }
        assert!(pages > 1);
        assert_eq!(items, expected);
        let q = query("epsilon", 0, 40);
        let expected = o16.expected(&q);
        assert!(!expected.is_empty() && expected.len() <= 64);
        let page = rank_routed(&l, &net, 0, v16.clone(), q.clone(), expected.len());
        o16.assert_hits(&page, &q);

        flush(&net);
        let g3 = window(&l, [300, 301, 302, 303, 304, 305, 306, 307], 30, 2);
        let b3 = publish_checked(&mut l, &g3, 17);
        o.apply_outcomes(0, &g3, &b3.outcomes);
        let o24 = o.clone();
        let v24 = view_of(&l);
        for text in [
            "alpha",
            "beta",
            "gamma",
            "zeta",
            "absent",
            "beta beta",
            "alpha epsilon",
        ] {
            let q = query(text, 0, 40);
            let page = rank_routed(&l, &net, 0, v24.clone(), q.clone(), 64);
            o24.assert_hits(&page, &q);
        }
        for (through, oracle) in [(8u64, &o8), (16, &o16)] {
            let view = at_cut(&l, 0, 0, through);
            let before_hist = counts(&net);
            for text in ["alpha", "beta", "absent"] {
                let q = query(text, 0, 40);
                let page = read_page(&l, 0, view.clone(), q.clone(), None, 64).unwrap();
                oracle.assert_hits(&page, &q);
            }
            assert_eq!(counts(&net), before_hist);
        }
        let Answer::Feed(feed) = l
            .read(0, Read::Follow(v16.clone(), v24.clone(), 8))
            .unwrap()
        else {
            panic!("third follow")
        };
        assert_eq!(feed.items, o24.expected_feed(16, 24));
        assert_eq!(
            point(&l, 0, v24.clone(), 10, Select::Latest).unwrap(),
            o24.expected_point(10, Select::Latest)
        );
        assert_eq!(counts(&net), [24, 1], "exact routed rank count per member");

        flush(&net);
        let votes_before = net.peers[0].lock().unwrap().snapshot().unwrap().work.votes;
        let counts_before_retry = counts(&net);
        for (txs, batch) in [(&g1, &b1), (&g2, &b2), (&g3, &b3)] {
            for (chunk, expected) in txs.chunks(4).zip(batch.outcomes.chunks(4)) {
                let got = l.certify(Mode::Ordered, chunk).unwrap();
                assert_eq!(got.reused, vec![true; chunk.len()]);
                assert_eq!(got.outcomes.as_slice(), expected);
            }
        }
        assert_eq!(l.head().slot, 24);
        assert_eq!(counts(&net), counts_before_retry);
        assert_eq!(
            net.peers[0].lock().unwrap().snapshot().unwrap().work.votes,
            votes_before
        );
        let q = query("alpha", 0, 40);
        assert_eq!(
            l.read(3, Read::Page(v24.clone(), q.clone(), None, 64)),
            Err(Failure::Rejected(branches::Error::Forbidden))
        );
        let mut forged = v24;
        forged.cut.commitment = "00".repeat(32);
        assert_eq!(
            l.read(0, Read::Page(forged, q, None, 64)),
            Err(Failure::Rejected(branches::Error::Stale))
        );
    })
}
