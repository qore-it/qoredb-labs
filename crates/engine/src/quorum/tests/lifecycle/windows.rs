use super::*;

fn first_window(l: &Leader<impl Network>) -> Vec<Transaction> {
    const TEXTS: [&str; 8] = [
        "alpha alpha",
        "alpha beta",
        "alpha gamma gamma",
        "beta gamma",
        "alpha delta",
        "delta",
        "gamma alpha alpha alpha",
        "epsilon",
    ];
    make_window(l, [100, 101, 102, 103, 104, 105, 106, 107], |i, t| {
        t.put(10 + i as u8, 10 + i as i64, TEXTS[i]).unwrap();
    })
}

fn second_window(l: &Leader<impl Network>) -> Vec<Transaction> {
    const TEXTS: [&str; 8] = [
        "alpha beta gamma",
        "beta beta",
        "alpha",
        "gamma gamma gamma",
        "delta alpha",
        "epsilon beta",
        "alpha epsilon epsilon",
        "gamma",
    ];
    make_window(l, [200, 201, 202, 203, 204, 205, 206, 207], |i, t| {
        t.put(20 + i as u8, 20 + i as i64, TEXTS[i]).unwrap();
    })
}

fn third_window(l: &Leader<impl Network>) -> Vec<Transaction> {
    make_window(
        l,
        [300, 301, 302, 303, 304, 305, 306, 307],
        |i, t| match i {
            0 => t.put(10, 30, "alpha alpha alpha beta").unwrap(),
            1 => t.put(11, 31, "gamma").unwrap(),
            2 => {
                t.put(12, 32, "beta beta").unwrap();
                t.put(30, 33, "alpha epsilon").unwrap();
            }
            3 => t.put(31, 34, "beta alpha").unwrap(),
            4 => t.put(32, 35, "alpha").unwrap(),
            5 => t.put(33, 36, "gamma gamma").unwrap(),
            6 => t.put(34, 37, "delta").unwrap(),
            _ => t.put(35, 38, "zeta").unwrap(),
        },
    )
}

fn check_cuts<N: Network>(l: &Leader<N>, o8: &Oracle, o16: &Oracle, o24: &Oracle) {
    for (through, oracle) in [(8u64, o8), (16, o16), (24, o24)] {
        let view = at_cut(l, 0, 0, through);
        for text in ["alpha", "beta", "gamma", "absent"] {
            check_search(l, 0, view.clone(), query(text, 0, 200), oracle);
        }
    }
}

#[test]
fn carry_inline_seal_windows_bound_debt_rank_searches_and_survive_reopen() {
    let d = Domain::new();
    let net = d.net(3, 7, 7, true);
    let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();
    let g1 = first_window(&l);
    let cut1 = l.prepare_cut(CutMode::InlineSeal, &g1).unwrap();
    let b1 = l.publish_cut(cut1).unwrap();
    assert_eq!(
        b1.outcomes
            .iter()
            .map(|d| d.receipt.sequence)
            .collect::<Vec<_>>(),
        (1..=8).collect::<Vec<_>>()
    );
    assert!(b1.outcomes.iter().all(|d| d.verdict == Verdict::Committed));
    assert_eq!(l.head().slot, 8);
    let mut oracle = Oracle::new();
    oracle.apply_outcomes(0, &g1, &b1.outcomes);
    let o8 = oracle.clone();
    for i in 0..2 {
        let r = net.peers[i].lock().unwrap();
        let s = r.snapshot().unwrap();
        assert_eq!((s.head.slot, s.pending), (8, None), "voter {i}");
        let c = r.closure().unwrap();
        assert_eq!(c.policy, Closure::Carry);
        assert_eq!((c.durable.slot, c.debt), (0, 8), "first run held at {i}");
        assert!(c.bytes > 0);
        let p = r.projection().unwrap();
        assert_eq!(
            (p.mode, p.debt),
            (Publication::Suffix, 8),
            "installer paused at {i}"
        );
    }
    check_search(&l, 0, view_of(&l), query("alpha", 0, 200), &oracle);
    check_search(&l, 0, view_of(&l), query("absent", 0, 200), &oracle);

    let g2 = second_window(&l);
    assert!(matches!(
        l.prepare_cut(CutMode::InlineSeal, &g2),
        Err(Failure::Limit)
    ));
    assert_eq!(l.certify(Mode::Ordered, &g2[..4]), Err(Failure::Limit));
    for i in 0..2 {
        let r = net.peers[i].lock().unwrap();
        assert_eq!(
            r.snapshot().unwrap().work.votes,
            8,
            "refusal costs no vote at {i}"
        );
        assert_eq!(r.projection().unwrap().debt, 8);
    }
    assert_eq!(l.head().slot, 8);

    flush(&net);
    for i in 0..2 {
        let r = net.peers[i].lock().unwrap();
        let c = r.closure().unwrap();
        assert_eq!((c.durable.slot, c.debt), (8, 0), "flush sealed at {i}");
        let p = r.projection().unwrap();
        assert_eq!((p.mode, p.durable, p.debt), (Publication::Suffix, 8, 0));
    }
    check_search(&l, 0, view_of(&l), query("beta", 0, 200), &o8);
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
    assert_eq!(l.head().slot, 16);
    oracle.apply_outcomes(0, &g2, &b2.outcomes);
    let o16 = oracle.clone();
    for i in 0..2 {
        let r = net.peers[i].lock().unwrap();
        let c = r.closure().unwrap();
        assert_eq!((c.durable.slot, c.debt), (8, 8), "second run held at {i}");
        assert_eq!(r.projection().unwrap().debt, 8);
    }
    flush(&net);
    for i in 0..2 {
        let r = net.peers[i].lock().unwrap();
        let c = r.closure().unwrap();
        assert_eq!((c.durable.slot, c.debt), (16, 0), "second flush at {i}");
        assert_eq!(r.projection().unwrap().debt, 0);
    }
    check_search(&l, 0, view_of(&l), query("gamma", 0, 200), &o16);
    check_search(&l, 0, at_cut(&l, 0, 0, 8), query("alpha", 0, 200), &o8);

    let g3 = third_window(&l);
    let cut3 = l.prepare_cut(CutMode::InlineSeal, &g3).unwrap();
    let b3 = l.publish_cut(cut3).unwrap();
    assert_eq!(
        b3.outcomes
            .iter()
            .map(|d| d.receipt.sequence)
            .collect::<Vec<_>>(),
        (17..=24).collect::<Vec<_>>()
    );
    assert!(b3.outcomes.iter().all(|d| d.verdict == Verdict::Committed));
    assert_eq!(l.head().slot, 24);
    oracle.apply_outcomes(0, &g3, &b3.outcomes);
    let o24 = oracle.clone();
    for i in 0..2 {
        let r = net.peers[i].lock().unwrap();
        let c = r.closure().unwrap();
        assert_eq!((c.durable.slot, c.debt), (16, 8), "third run held at {i}");
    }
    flush(&net);
    for i in 0..2 {
        let r = net.peers[i].lock().unwrap();
        let c = r.closure().unwrap();
        assert_eq!((c.durable.slot, c.debt), (24, 0), "third flush at {i}");
        assert_eq!(r.projection().unwrap().debt, 0);
    }
    check_cuts(&l, &o8, &o16, &o24);
    let old = hits(&l, 0, at_cut(&l, 0, 0, 8), query("alpha", 0, 200), 64).unwrap();
    assert!(old.items.iter().any(|h| h.doc.key == 11));
    assert!(old.items.iter().all(|h| h.score.is_some()));
    let latest = hits(&l, 0, view_of(&l), query("alpha", 0, 200), 64).unwrap();
    assert!(!latest.items.iter().any(|h| h.doc.key == 11));
    assert!(latest.items.iter().all(|h| h.score.is_some()));
    let missing = hits(&l, 0, view_of(&l), query("absent", 0, 200), 64).unwrap();
    assert!(missing.items.is_empty());
    check_feed(&l, 0, view_of(&l), &oracle);

    for (txs, outcomes) in [
        (&g1, &b1.outcomes),
        (&g2, &b2.outcomes),
        (&g3, &b3.outcomes),
    ] {
        assert_eq!(&retry_exact(&mut l, txs), outcomes);
    }
    assert_eq!(l.head().slot, 24, "retry adds no position");
    for i in 0..2 {
        let r = net.peers[i].lock().unwrap();
        assert_eq!(
            r.snapshot().unwrap().work.votes,
            24,
            "retry adds no vote at {i}"
        );
    }
    drop(l);
    drop(net);

    let reopened = d.reopen(3);
    let mut l = Leader::elect(d.cfg, 2, reopened).unwrap();
    assert_eq!(l.head().slot, 24);
    for (txs, outcomes) in [
        (&g1, &b1.outcomes),
        (&g2, &b2.outcomes),
        (&g3, &b3.outcomes),
    ] {
        assert_eq!(&retry_exact(&mut l, txs), outcomes);
    }
    assert_eq!(l.head().slot, 24);
    check_cuts(&l, &o8, &o16, &o24);
    let latest = hits(&l, 0, view_of(&l), query("alpha", 0, 200), 64).unwrap();
    assert!(!latest.items.iter().any(|h| h.doc.key == 11));
    assert!(latest.items.iter().all(|h| h.score.is_some()));
    let missing = hits(&l, 0, view_of(&l), query("absent", 0, 200), 64).unwrap();
    assert!(missing.items.is_empty());
    check_feed(&l, 0, view_of(&l), &oracle);
}
