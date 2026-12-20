use super::support::*;
use super::*;
use std::sync::{Arc, Mutex};

#[test]
fn reopen_drops_native_and_serves_materialized_history_exactly() {
    fixture(|cfg, net, root| {
        setup(&net, indexed::native::Policy::Adaptive);
        let net = TestNet { mask: 3, ..net };
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut o = Oracle::new();
        let mut rounds: Vec<(Vec<Transaction>, Vec<Decision>)> = Vec::new();
        let mut snapshots = Vec::new();
        for (tag, ids, base, first) in [
            (
                0usize,
                [100u64, 101, 102, 103, 104, 105, 106, 107],
                10u8,
                1u64,
            ),
            (1, [200, 201, 202, 203, 204, 205, 206, 207], 20, 9),
            (2, [300, 301, 302, 303, 304, 305, 306, 307], 30, 17),
        ] {
            let txs = window(&l, ids, base, tag);
            let batch = publish_checked(&mut l, &txs, first);
            o.apply_outcomes(0, &txs, &batch.outcomes);
            flush(&net);
            let v = view_of(&l);
            let q = query("alpha", 0, 40);
            let page = rank_routed(&l, &net, 0, v, q.clone(), 64);
            o.assert_hits(&page, &q);
            rounds.push((txs, batch.outcomes.clone()));
            snapshots.push(o.clone());
        }
        assert_eq!(l.head().slot, 24);
        drop(l);
        drop(net);

        let peers: [Mutex<Replica>; 3] = std::array::from_fn(|i| {
            let mut r = Replica::open(&root.join(i.to_string()), cfg, i as u8).unwrap();
            r.use_closure(Closure::Carry).unwrap();
            assert_eq!(r.native_queries(), None);
            Mutex::new(r)
        });
        let reopened = TestNet {
            peers: Arc::new(peers),
            mask: 3,
            accept: 7,
            learn: 7,
        };
        for i in 0..3 {
            assert_eq!(native_queries(&reopened, i), None);
        }
        let mut l = Leader::elect(cfg, 2, reopened.clone()).unwrap();
        assert_eq!(l.head().slot, 24);
        for (txs, expected) in &rounds {
            for (chunk, want) in txs.chunks(4).zip(expected.chunks(4)) {
                let got = l.certify(Mode::Ordered, chunk).unwrap();
                assert_eq!(got.reused, vec![true; chunk.len()]);
                assert_eq!(got.outcomes.as_slice(), want);
            }
        }
        assert_eq!(l.head().slot, 24);
        for (through, oracle) in [
            (8u64, &snapshots[0]),
            (16, &snapshots[1]),
            (24, &snapshots[2]),
        ] {
            let view = at_cut(&l, 0, 0, through);
            for text in ["alpha", "beta", "gamma", "absent"] {
                let q = query(text, 0, 40);
                let page = read_page(&l, 0, view.clone(), q.clone(), None, 64).unwrap();
                oracle.assert_hits(&page, &q);
                assert_eq!(native_queries(&reopened, 0), None);
            }
        }
        let v24 = view_of(&l);
        for key in [10u8, 20, 30] {
            assert_eq!(
                point(&l, 0, v24.clone(), key, Select::Latest).unwrap(),
                snapshots[2].expected_point(key, Select::Latest)
            );
        }
        let v16 = at_cut(&l, 0, 0, 16);
        let Answer::Feed(feed) = l.read(0, Read::Follow(v16, v24, 8)).unwrap() else {
            panic!("follow after reopen")
        };
        assert_eq!(feed.items, snapshots[2].expected_feed(16, 24));
    })
}

#[test]
fn lagging_voter_is_repaired_without_trusting_native_projection() {
    fixture(|cfg, net, root| {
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
        {
            let r = net.peers[2].lock().unwrap();
            assert_eq!(r.snapshot().unwrap().head.slot, 0);
            assert_eq!(r.native_queries(), None);
        }
        assert!(native_queries(&net, 0).unwrap() > 0);
        drop(l);
        drop(net);

        let peers: [Mutex<Replica>; 3] = std::array::from_fn(|i| {
            let mut r = Replica::open(&root.join(i.to_string()), cfg, i as u8).unwrap();
            r.use_closure(Closure::Carry).unwrap();
            assert_eq!(r.native_queries(), None);
            Mutex::new(r)
        });
        assert_eq!(peers[2].lock().unwrap().snapshot().unwrap().head.slot, 0);
        let reopened = TestNet {
            peers: Arc::new(peers),
            mask: 5,
            accept: 7,
            learn: 7,
        };
        let mut l = Leader::elect(cfg, 2, reopened.clone()).unwrap();
        assert_eq!(l.head().slot, 8);
        for i in 0..3 {
            assert_eq!(native_queries(&reopened, i), None);
        }
        {
            let r = reopened.peers[2].lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!(s.head.slot, 8);
            assert_eq!(s.pending, None);
            assert_eq!(s.work.copied, 8, "lagging voter repaired inside bound");
        }
        let mut offset = 0;
        for chunk in g1.chunks(4) {
            let got = l.certify(Mode::Ordered, chunk).unwrap();
            assert_eq!(got.reused, vec![true; chunk.len()]);
            assert_eq!(
                got.outcomes.as_slice(),
                &b1.outcomes[offset..offset + chunk.len()]
            );
            offset += chunk.len();
        }
        assert_eq!(l.head().slot, 8);
        let v = view_of(&l);
        for text in ["alpha", "beta", "gamma", "absent"] {
            let q = query(text, 0, 40);
            let page = read_page(&l, 0, v.clone(), q.clone(), None, 64).unwrap();
            o.assert_hits(&page, &q);
            assert_eq!(native_queries(&reopened, 0), None);
        }
        let q = query("alpha beta", 0, 40);
        let Value::Answer(Answer::Hits(page)) = member_read(
            cfg,
            &reopened,
            2,
            2,
            l.head(),
            0,
            Read::Page(v.clone(), q.clone(), None, 64),
        )
        .unwrap() else {
            panic!("repaired member hits")
        };
        o.assert_hits(&page, &q);
        assert_eq!(
            point(&l, 0, v, 10, Select::Latest).unwrap(),
            o.expected_point(10, Select::Latest)
        );
    })
}
