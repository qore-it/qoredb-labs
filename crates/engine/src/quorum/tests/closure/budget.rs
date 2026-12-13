use super::*;

/// Every mode retains eight uninstalled positions; a ninth ordinary offer is
/// refused before any voter is asked, and an explicit flush seals first.
#[test]
fn eight_uninstalled_positions_are_held_and_a_ninth_fails_before_voting() {
    for mode in MODES {
        let c = Cluster::new(mode);
        let net = c.net(mode, 3, 7, 7);
        let mut l = Leader::elect(c.cfg, 1, net.clone()).unwrap();
        for id in 1..=8 {
            assert_eq!(l.commit(&single(&l, id)).unwrap().sequence, id);
        }
        assert_eq!(l.head().slot, 8);
        for i in 0..2 {
            let r = net.peers[i].lock().unwrap();
            assert_eq!(r.snapshot().unwrap().work.votes, 8, "voter {i}");
            let projection = r.projection().unwrap();
            assert_eq!(projection.debt, 8, "eight uninstalled positions at {i}");
            assert_eq!(projection.head.slot, 8);
            if lagging(mode) {
                assert_eq!(held(&r, mode), (7, 1), "previous position folded at {i}");
            } else {
                assert_eq!(held(&r, mode), (8, 0), "sealed on learn at {i}");
            }
        }
        let refused = single(&l, 9);
        assert_eq!(l.commit(&refused), Err(Failure::Limit));
        for i in 0..2 {
            let r = net.peers[i].lock().unwrap();
            assert_eq!(
                r.snapshot().unwrap().work.votes,
                8,
                "a refused offer consumes no vote at {i}"
            );
            if lagging(mode) {
                assert_eq!(held(&r, mode), (7, 1));
            } else {
                assert_eq!(held(&r, mode), (8, 0));
            }
        }
        assert_eq!(l.head().slot, 8);
        for i in 0..2 {
            let mut r = net.peers[i].lock().unwrap();
            r.flush_projection().unwrap();
            let projection = r.projection().unwrap();
            assert_eq!(projection.debt, 0);
            assert_eq!(projection.durable, 8);
            assert_eq!(
                held(&r, mode),
                (8, 0),
                "flush seals before installation at {i}"
            );
        }
    }
}

/// A voter four positions behind is caught up by a donor and then votes again.
#[test]
fn a_voter_lagging_within_the_budget_is_caught_up_exactly_by_a_donor() {
    for mode in MODES {
        let c = Cluster::new(mode);
        let net = c.net(mode, 3, 7, 7);
        let mut l = Leader::elect(c.cfg, 1, net.clone()).unwrap();
        let batch = group(&l, 1);
        let saved = l.certify(Mode::Ordered, &batch).unwrap();
        assert_eq!(l.head().slot, 4);
        drop(l);
        drop(net);
        let all = c.all(mode);
        let mut l = Leader::elect(c.cfg, 2, all.clone()).unwrap();
        assert_eq!(l.head().slot, 4);
        for i in 0..3 {
            let r = all.peers[i].lock().unwrap();
            assert_eq!(r.snapshot().unwrap().head.slot, 4, "voter {i}");
            assert_eq!(pending(&r), None, "voter {i}");
            held(&r, mode);
        }
        {
            let work = all.peers[2].lock().unwrap().snapshot().unwrap().work;
            assert!(
                work.learned >= 4,
                "the lagging voter learned or copied the whole run"
            );
        }
        assert_eq!(
            l.certify(Mode::Ordered, &batch).unwrap().outcomes,
            saved.outcomes
        );
        assert_eq!(latest(&l, 4, 9).as_deref(), Some("wide 1 3"));
    }
}

/// An unresolved four-position group leaves only four positions of takeover
/// budget, so a voter eight behind cannot be enlisted; the surviving pair still
/// adopts the group exactly, and the stranded voter stays out.
#[test]
fn an_unresolved_group_plus_a_full_lag_exceeds_the_takeover_budget() {
    for mode in MODES {
        let c = Cluster::new(mode);
        let net = c.net(mode, 3, 7, 7);
        let mut seed = Leader::elect(c.cfg, 1, net.clone()).unwrap();
        for id in 1..=8 {
            seed.commit(&single(&seed, id)).unwrap();
        }
        assert_eq!(seed.head().slot, 8);
        let batch = group(&seed, 1);
        net.peers[0].lock().unwrap().flush_projection().unwrap();
        let mut stall = Leader::elect(
            c.cfg,
            2,
            TestNet {
                accept: 2,
                ..net.clone()
            },
        )
        .unwrap();
        assert_eq!(stall.certify(Mode::Ordered, &batch), Err(Failure::Unknown));
        assert_eq!(stall.head().slot, 8);
        let pending_group = net.peers[1].lock().unwrap().snapshot().unwrap().pending;
        assert!(pending_group.is_some(), "the group is still only a vote");
        drop(stall);
        drop(seed);
        drop(net);
        let lagging = c.net(mode, 6, 7, 7);
        {
            let r = lagging.peers[1].lock().unwrap();
            assert_eq!(r.snapshot().unwrap().head.slot, 8);
            assert_eq!(pending(&r), pending_group.map(|p| p.slot));
            expect(&r, mode, 8, 8, 0);
            let r = lagging.peers[2].lock().unwrap();
            assert_eq!(r.snapshot().unwrap().head.slot, 0);
        }
        assert!(matches!(
            Leader::elect(c.cfg, 3, lagging.clone()),
            Err(Failure::Limit)
        ));
        let pending = lagging.peers[1]
            .lock()
            .unwrap()
            .snapshot()
            .unwrap()
            .pending
            .unwrap();
        let packet = Packet {
            config: c.cfg,
            member: 1,
            term: 3,
            call: Call::Read(pending, 0, Read::View(0, None)),
        };
        assert!(matches!(ask(&lagging, 1, packet), Err(Failure::Stale)));
        drop(lagging);
        let repaired = c.net(mode, 3, 7, 7);
        let mut l = Leader::elect(c.cfg, 4, repaired.clone()).unwrap();
        assert_eq!(l.head().slot, 12, "the pair adopts the pending group");
        let replay = l.certify(Mode::Ordered, &batch).unwrap();
        assert_eq!(replay.reused, [true; 4]);
        assert_eq!(
            replay
                .outcomes
                .iter()
                .map(|d| d.receipt.sequence)
                .collect::<Vec<_>>(),
            [9, 10, 11, 12]
        );
        assert_eq!(l.head().slot, 12, "the group is not proposed again");
        assert_eq!(latest(&l, 12, 1).as_deref(), Some("8"));
        assert_eq!(latest(&l, 12, 9).as_deref(), Some("wide 1 3"));
        assert_eq!(latest(&l, 4, 9), None, "no earlier cut shows the group");
        drop(l);
        drop(repaired);
        let blocked = c.net(mode, 6, 7, 7);
        {
            let r = blocked.peers[2].lock().unwrap();
            assert_eq!(
                r.snapshot().unwrap().head.slot,
                0,
                "the voter was not repaired"
            );
        }
        assert!(matches!(
            Leader::elect(c.cfg, 5, blocked.clone()),
            Err(Failure::Limit)
        ));
        drop(blocked);
        let pair = c.net(mode, 3, 7, 7);
        let l = Leader::elect(c.cfg, 6, pair).unwrap();
        assert_eq!(l.head().slot, 12);
        assert_eq!(latest(&l, 12, 9).as_deref(), Some("wide 1 3"));
    }
}
