use super::*;

/// Two acknowledged groups, no flush, a real restart: the folded group is
/// durable, the last run is pending, and re-election repeats both exactly.
#[test]
fn two_acknowledged_groups_reelect_exactly_without_a_flush() {
    for mode in MODES {
        let c = Cluster::new(mode);
        let net = c.all(mode);
        let mut l = Leader::elect(c.cfg, 1, net.clone()).unwrap();
        let g1 = group(&l, 1);
        let b1 = l.certify(Mode::Ordered, &g1).unwrap();
        assert_eq!(l.head().slot, 4);
        let g2 = group(&l, 2);
        let b2 = l.certify(Mode::Ordered, &g2).unwrap();
        assert_eq!(l.head().slot, 8);
        for i in 0..3 {
            let r = net.peers[i].lock().unwrap();
            assert_eq!(pending(&r), None, "no unresolved vote after an ACK at {i}");
            assert_eq!(r.snapshot().unwrap().work.learned, 8, "voter {i}");
            if lagging(mode) {
                expect(&r, mode, 8, 4, 4);
            } else {
                expect(&r, mode, 8, 8, 0);
            }
        }
        drop(l);
        drop(net);
        let pair = c.net(mode, 3, 7, 7);
        for i in 0..2 {
            let r = pair.peers[i].lock().unwrap();
            let s = r.snapshot().unwrap();
            if lagging(mode) {
                assert_eq!(
                    r.closure().unwrap().durable.slot,
                    4,
                    "the previous run is folded at {i}"
                );
                assert_eq!(s.head.slot, 4, "only the folded run is proven at {i}");
                assert_eq!(pending(&r), Some(8), "the last run is pending at {i}");
            } else {
                assert_eq!(
                    r.closure().unwrap().durable.slot,
                    8,
                    "both runs are sealed at {i}"
                );
                assert_eq!(s.head.slot, 8, "voter {i}");
                assert_eq!(pending(&r), None, "voter {i}");
            }
        }
        let mut l = Leader::elect(c.cfg, 2, pair.clone()).unwrap();
        assert_eq!(l.head().slot, 8);
        assert_eq!(l.certify(Mode::Ordered, &g1).unwrap().outcomes, b1.outcomes);
        assert_eq!(l.certify(Mode::Ordered, &g2).unwrap().outcomes, b2.outcomes);
        assert_eq!(
            l.head().slot,
            8,
            "an acknowledged position is never repeated"
        );
        assert_eq!(latest(&l, 4, 9).as_deref(), Some("wide 1 3"));
        assert_eq!(latest(&l, 8, 9).as_deref(), Some("wide 2 3"));
        for i in 0..2 {
            let mut r = pair.peers[i].lock().unwrap();
            r.flush_projection().unwrap();
            assert_eq!(held(&r, mode), (8, 0), "flush seals at {i}");
            assert_eq!(r.projection().unwrap().debt, 0, "installed at {i}");
        }
        drop(l);
        drop(pair);
        let reopened = c.net(mode, 3, 7, 7);
        let l = Leader::elect(c.cfg, 3, reopened).unwrap();
        assert_eq!(l.head().slot, 8);
        assert_eq!(latest(&l, 8, 9).as_deref(), Some("wide 2 3"));
    }
}

/// An uncertain last group reopens, refuses an old term and re-elects exactly;
/// a lost term packet has no authority either.
#[test]
fn an_uncertain_last_group_reopens_and_fences_old_terms() {
    for mode in MODES {
        let c = Cluster::new(mode);
        let net = c.net(mode, 3, 7, 7);
        let mut l = Leader::elect(c.cfg, 1, net.clone()).unwrap();
        let batch = group(&l, 5);
        let saved = l.certify(Mode::Ordered, &batch).unwrap();
        assert_eq!(l.head().slot, 4);
        for i in 0..2 {
            let r = net.peers[i].lock().unwrap();
            if lagging(mode) {
                expect(&r, mode, 4, 0, 4);
            } else {
                expect(&r, mode, 4, 4, 0);
            }
            assert!(
                r.snapshot().unwrap().pending.is_none(),
                "voter {i} after an ACK"
            );
        }
        drop(l);
        drop(net);
        let pair = c.net(mode, 3, 7, 7);
        for i in 0..2 {
            let r = pair.peers[i].lock().unwrap();
            let s = r.snapshot().unwrap();
            if lagging(mode) {
                assert_eq!(s.head.slot, 0, "unsealed positions are not proven at {i}");
                assert_eq!(pending(&r), Some(4), "the run is pending at {i}");
                assert_eq!(r.closure().unwrap().durable.slot, 0, "voter {i}");
            } else {
                assert_eq!(s.head.slot, 4, "voter {i}");
                assert_eq!(pending(&r), None, "voter {i}");
                assert_eq!(r.closure().unwrap().durable.slot, 4, "voter {i}");
            }
        }
        let stale = Packet {
            config: c.cfg,
            member: 0,
            term: 1,
            call: Call::Promise,
        };
        assert!(matches!(ask(&pair, 0, stale), Err(Failure::Stale)));
        let mut l = Leader::elect(c.cfg, 2, pair.clone()).unwrap();
        assert_eq!(l.head().slot, 4);
        assert_eq!(
            l.certify(Mode::Ordered, &batch).unwrap().outcomes,
            saved.outcomes
        );
        assert_eq!(l.head().slot, 4);
        let lost = Packet {
            config: c.cfg,
            member: 0,
            term: 0,
            call: Call::Promise,
        };
        assert!(matches!(ask(&pair, 0, lost), Err(Failure::Stale)));
        for i in 0..2 {
            let mut r = pair.peers[i].lock().unwrap();
            r.flush_projection().unwrap();
            assert_eq!(held(&r, mode), (4, 0), "flush seals at {i}");
        }
        assert_eq!(latest(&l, 4, 9).as_deref(), Some("wide 5 3"));
    }
}
