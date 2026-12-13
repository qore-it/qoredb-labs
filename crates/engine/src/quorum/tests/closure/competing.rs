use super::*;

/// Two isolated ballots of different widths sit at the same head in different
/// terms. Election must take the higher term whatever its width, and no reader
/// or retry may recover the loser.
#[test]
fn the_highest_ballot_wins_regardless_of_proposal_width() {
    for mode in MODES {
        assert_eq!(
            contest(mode, true),
            (1, Some("1".into()), None),
            "narrow later term beats an isolated wide tail"
        );
        assert_eq!(
            contest(mode, false),
            (4, None, Some("wide 1 3".into())),
            "wide later term beats an isolated narrow tail"
        );
    }
}

fn contest(mode: Closure, first_wide: bool) -> (u64, Option<String>, Option<String>) {
    let c = Cluster::new(mode);
    let net = c.all(mode);
    {
        let mut first = Leader::elect(
            c.cfg,
            1,
            TestNet {
                accept: 1,
                learn: 0,
                ..net.clone()
            },
        )
        .unwrap();
        stage(&mut first, first_wide);
        assert_eq!(first.head().slot, 0, "an isolated ballot advances nothing");
    }
    {
        let mut second = Leader::elect(
            c.cfg,
            2,
            TestNet {
                mask: 6,
                accept: 2,
                ..net.clone()
            },
        )
        .unwrap();
        stage(&mut second, !first_wide);
        assert_eq!(second.head().slot, 0, "a second isolated ballot");
    }
    drop(net);
    let all = c.all(mode);
    let third = Leader::elect(c.cfg, 3, all.clone()).unwrap();
    let at = third.head().slot;
    let seen = (at, latest(&third, at, 1), latest(&third, at, 9));
    for i in 0..3 {
        let r = all.peers[i].lock().unwrap();
        assert_eq!(r.snapshot().unwrap().head.slot, at, "voter {i}");
        assert!(
            r.snapshot().unwrap().pending.is_none(),
            "no vote survives the election at voter {i}"
        );
        held(&r, mode);
    }
    seen
}

fn stage(l: &mut Leader<TestNet>, wide: bool) {
    if wide {
        let batch = group(l, 1);
        assert_eq!(l.certify(Mode::Ordered, &batch), Err(Failure::Unknown));
    } else {
        let command = single(l, 1);
        assert_eq!(l.commit(&command), Err(Failure::Unknown));
    }
}

/// A replaced tail stays gone when the voter that still holds it is repaired,
/// and a retried proposal lands on new positions only.
#[test]
fn a_supplanted_tail_is_not_revived_by_a_lagging_voter() {
    for mode in MODES {
        let c = Cluster::new(mode);
        let net = c.all(mode);
        {
            let mut first = Leader::elect(
                c.cfg,
                1,
                TestNet {
                    accept: 1,
                    learn: 0,
                    ..net.clone()
                },
            )
            .unwrap();
            let wide = group(&first, 1);
            assert_eq!(first.certify(Mode::Ordered, &wide), Err(Failure::Unknown));
        }
        {
            let mut second = Leader::elect(
                c.cfg,
                2,
                TestNet {
                    mask: 6,
                    ..net.clone()
                },
            )
            .unwrap();
            assert_eq!(second.commit(&single(&second, 1)).unwrap().sequence, 1);
            assert_eq!(second.head().slot, 1);
        }
        let mut third = Leader::elect(c.cfg, 3, net.clone()).unwrap();
        assert_eq!(third.head().slot, 1);
        assert_eq!(latest(&third, 1, 9), None, "the wide tail was never chosen");
        assert_eq!(latest(&third, 1, 1).as_deref(), Some("1"));
        let fresh = group(&third, 2);
        let plan = third.certify(Mode::Ordered, &fresh).unwrap();
        assert_eq!(
            plan.outcomes
                .iter()
                .map(|d| d.receipt.sequence)
                .collect::<Vec<_>>(),
            [2, 3, 4, 5],
            "the old writers get new positions, not the old ones"
        );
        assert_eq!(latest(&third, 5, 9).as_deref(), Some("wide 2 3"));
        assert_eq!(latest(&third, 5, 1).as_deref(), Some("1"));
        for i in 0..3 {
            let r = net.peers[i].lock().unwrap();
            assert_eq!(r.snapshot().unwrap().head.slot, 5, "voter {i}");
            assert!(r.snapshot().unwrap().pending.is_none(), "voter {i}");
        }
    }
}

/// One ordinary single and one checked run of four in the same term must
/// re-elect exactly, keeping their separate widths.
#[test]
fn an_ordinary_single_and_a_checked_group_inside_one_term_reelect_exactly() {
    for mode in MODES {
        let c = Cluster::new(mode);
        let net = c.net(mode, 3, 7, 7);
        let mut l = Leader::elect(c.cfg, 1, net.clone()).unwrap();
        let command = single(&l, 3);
        let first = l.commit(&command).unwrap();
        assert_eq!(first.sequence, 1);
        let batch = group(&l, 2);
        let plan = l.certify(Mode::Ordered, &batch).unwrap();
        assert_eq!(
            plan.outcomes
                .iter()
                .map(|d| d.receipt.sequence)
                .collect::<Vec<_>>(),
            [2, 3, 4, 5]
        );
        assert_eq!(l.head().slot, 5);
        for i in 0..2 {
            let r = net.peers[i].lock().unwrap();
            assert_eq!(pending(&r), None, "no unresolved vote at voter {i}");
            if lagging(mode) {
                expect(&r, mode, 5, 1, 4);
            } else {
                expect(&r, mode, 5, 5, 0);
            }
        }
        drop(l);
        drop(net);
        let pair = c.net(mode, 3, 7, 7);
        {
            let r = pair.peers[0].lock().unwrap();
            let s = r.snapshot().unwrap();
            if lagging(mode) {
                assert_eq!(
                    r.closure().unwrap().durable.slot,
                    1,
                    "only the single is sealed"
                );
                assert_eq!(s.head.slot, 1, "the held run is not proven yet");
                assert_eq!(pending(&r), Some(5), "positions 2..5 are pending");
            } else {
                assert_eq!(r.closure().unwrap().durable.slot, 5);
                assert_eq!(s.head.slot, 5);
                assert_eq!(pending(&r), None);
            }
        }
        let mut successor = Leader::elect(c.cfg, 2, pair).unwrap();
        assert_eq!(successor.head().slot, 5);
        assert_eq!(successor.commit(&command).unwrap(), first);
        assert_eq!(
            successor.certify(Mode::Ordered, &batch).unwrap().outcomes,
            plan.outcomes
        );
        assert_eq!(
            successor.head().slot,
            5,
            "no acknowledged position is repeated"
        );
        assert_eq!(latest(&successor, 5, 1).as_deref(), Some("3"));
        assert_eq!(latest(&successor, 5, 9).as_deref(), Some("wide 2 3"));
    }
}
