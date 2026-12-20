use super::*;

fn window_text(tag: usize, i: usize) -> String {
    let words = [
        "alpha beta",
        "gamma alpha",
        "beta gamma",
        "delta alpha",
        "epsilon",
        "alpha alpha",
        "gamma",
        "beta delta",
    ];
    format!("tag {tag} item {i} {}", words[(i + tag) % words.len()])
}

fn fresh_window(l: &Leader<impl Network>, ids: [u64; 8], base: u8, tag: usize) -> Vec<Transaction> {
    make_window(l, ids, |i, t| {
        let text = window_text(tag, i);
        t.put(base + i as u8, 100 + (tag * 10 + i) as i64, &text)
            .unwrap();
    })
}

#[test]
fn lost_learning_repairs_lagging_members_within_the_bound_and_refuses_excess_reopen() {
    for learn in [0u8, 1] {
        let d = Domain::new();
        let net = d.net(3, 7, learn, true);
        let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();
        let g1 = fresh_window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 1);
        let cut1 = l.prepare_cut(CutMode::InlineSeal, &g1).unwrap();
        assert_eq!(l.publish_cut(cut1), Err(Failure::Unknown), "learn={learn}");
        assert_eq!(l.read(0, Read::View(0, None)), Err(Failure::Unknown));
        for i in 0..2 {
            let r = net.peers[i].lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!(s.work.votes, 8, "learn={learn} voter {i}");
            if learn == 0 {
                assert_eq!((s.head.slot, pending(&r)), (0, Some(8)), "voter {i}");
            } else if i == 0 {
                assert_eq!((s.head.slot, pending(&r)), (8, None), "learned voter {i}");
            } else {
                assert_eq!((s.head.slot, pending(&r)), (0, Some(8)), "voter {i}");
            }
        }
        {
            let r = net.peers[2].lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!((s.head.slot, pending(&r), s.work.votes), (0, None, 0));
        }

        drop(l);
        let repair = TestNet {
            learn: 7,
            ..net.clone()
        };
        let mut l = Leader::elect(d.cfg, 2, repair).unwrap();
        assert_eq!(l.head().slot, 8);
        for i in 0..2 {
            let r = net.peers[i].lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!(
                (s.head.slot, pending(&r)),
                (8, None),
                "learn={learn} voter {i}"
            );
            if learn == 1 && i == 1 {
                assert_eq!(s.work.copied, 8, "lagging voter repaired by donor");
            }
        }
        let outcomes1 = retry_exact(&mut l, &g1);
        assert_eq!(
            outcomes1
                .iter()
                .map(|d| d.receipt.sequence)
                .collect::<Vec<_>>(),
            (1..=8).collect::<Vec<_>>()
        );
        assert!(outcomes1.iter().all(|d| d.verdict == Verdict::Committed));
        assert_eq!(l.head().slot, 8, "lost learning grants no second decision");
        let mut oracle = Oracle::new();
        oracle.apply_outcomes(0, &g1, &outcomes1);
        let o8 = oracle.clone();
        check_search(&l, 0, view_of(&l), query("alpha", 0, 200), &oracle);
        check_search(&l, 0, view_of(&l), query("absent", 0, 200), &oracle);

        flush(&net);
        for i in 0..2 {
            let r = net.peers[i].lock().unwrap();
            let c = r.closure().unwrap();
            assert_eq!((c.durable.slot, c.debt), (8, 0), "sealed at {i}");
            assert_eq!(r.projection().unwrap().debt, 0);
        }
        drop(l);
        drop(net);

        let reopened = d.reopen(5);
        let l = Leader::elect(d.cfg, 3, reopened.clone()).unwrap();
        assert_eq!(l.head().slot, 8);
        {
            let r = reopened.peers[2].lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!((s.head.slot, pending(&r)), (8, None));
            assert_eq!(
                s.work.copied, 8,
                "eight-position lag repaired inside the bound"
            );
        }
        let head3 = l.head().clone();
        let member2 = Member::new(&d, &reopened, 2, 3, &head3);
        let v2 = match member2.read(0, Read::View(0, None)).unwrap() {
            Value::Answer(Answer::View(v)) => v,
            _ => panic!("expected repaired member view"),
        };
        let q = query("alpha", 0, 200);
        let page = member2.hits(0, v2, q.clone(), 64).unwrap();
        assert_page(&page, &oracle.expected(&q));
        check_search(&l, 0, view_of(&l), q, &oracle);
        flush(&reopened);
        drop(l);

        let pair = TestNet {
            mask: 3,
            ..reopened.clone()
        };
        let mut l = Leader::elect(d.cfg, 4, pair.clone()).unwrap();
        assert_eq!(l.head().slot, 8);
        let g2 = fresh_window(&l, [200, 201, 202, 203, 204, 205, 206, 207], 30, 2);
        let cut2 = l.prepare_cut(CutMode::InlineSeal, &g2).unwrap();
        let b2 = l.publish_cut(cut2).unwrap();
        assert_eq!(
            b2.outcomes
                .iter()
                .map(|d| d.receipt.sequence)
                .collect::<Vec<_>>(),
            (9..=16).collect::<Vec<_>>()
        );
        oracle.apply_outcomes(0, &g2, &b2.outcomes);
        let o16 = oracle.clone();
        flush(&pair);
        let g3 = fresh_window(&l, [300, 301, 302, 303, 304, 305, 306, 307], 50, 3);
        let cut3 = l.prepare_cut(CutMode::InlineSeal, &g3).unwrap();
        let b3 = l.publish_cut(cut3).unwrap();
        assert_eq!(
            b3.outcomes
                .iter()
                .map(|d| d.receipt.sequence)
                .collect::<Vec<_>>(),
            (17..=24).collect::<Vec<_>>()
        );
        oracle.apply_outcomes(0, &g3, &b3.outcomes);
        let o24 = oracle.clone();
        flush(&pair);
        assert_eq!(l.head().slot, 24);
        drop(l);
        drop(pair);
        drop(reopened);

        let final_net = d.reopen(5);
        assert!(matches!(
            Leader::elect(d.cfg, 5, final_net.clone()),
            Err(Failure::Limit)
        ));
        {
            let r = final_net.peers[2].lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!(
                (s.head.slot, pending(&r)),
                (8, None),
                "sixteen-position lag stays out"
            );
        }
        let masked3 = TestNet {
            mask: 3,
            ..final_net
        };
        let mut l = Leader::elect(d.cfg, 6, masked3).unwrap();
        assert_eq!(l.head().slot, 24);
        assert_eq!(retry_exact(&mut l, &g1), outcomes1);
        assert_eq!(retry_exact(&mut l, &g2), b2.outcomes);
        assert_eq!(retry_exact(&mut l, &g3), b3.outcomes);
        assert_eq!(l.head().slot, 24);
        for (through, snapshot) in [(8u64, &o8), (16, &o16), (24, &o24)] {
            let view = at_cut(&l, 0, 0, through);
            for text in ["alpha", "beta", "absent"] {
                check_search(&l, 0, view.clone(), query(text, 0, 200), snapshot);
            }
        }
        let latest = view_of(&l);
        check_search(&l, 0, latest.clone(), query("gamma", 0, 200), &oracle);
        check_search(&l, 0, latest.clone(), query("absent", 0, 200), &oracle);
        check_feed(&l, 0, latest, &oracle);
    }
}
