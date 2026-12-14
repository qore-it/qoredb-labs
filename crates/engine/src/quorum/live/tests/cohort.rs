use super::*;

const ROOM: Capacity = Capacity {
    available_bytes: 4194304,
    incoming_bytes: 2097152,
    installs: 4,
    arrivals: 2,
};

fn cohort(layout: Layout, check: impl FnOnce(&Path, Config, [Replica; 2], Learner, Vec<Piece>)) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("nodes");
    let cfg = bootstrap_with(&root, [1, 2, 3], layout).unwrap();
    std::fs::remove_dir_all(root.join("0")).unwrap();
    let mut donors = fill(
        cfg,
        [1, 2].map(|i| Replica::open(&root.join(i.to_string()), cfg, i).unwrap()),
        1,
        4,
    );
    let mut learner = Learner::open(&root.join("learner"), cfg).unwrap();
    let w = Window::prefix(donors.each_ref(), learner.base().unwrap(), 0, ROOM, 99)
        .unwrap()
        .unwrap();
    learner.begin(&w).unwrap();
    let pieces = (1..=4)
        .map(|i| donors[0].export(&w, i, false).unwrap())
        .collect();
    check(&root, cfg, donors, learner, pieces)
}

#[test]
fn a_new_donor_term_can_finish_the_original_durable_window() {
    cohort(Layout::Striped, |root, cfg, d, mut t, records| {
        let prior = t.pending_window().unwrap().unwrap().clone();
        t.install_run(&records[..1]).unwrap();
        drop(t);
        let mut d = fill(cfg, d, 2, 3);
        let mut t = Learner::open(&root.join("learner"), cfg).unwrap();
        let changed = Window::prefix(d.each_ref(), t.base().unwrap(), 0, ROOM, u64::MAX)
            .unwrap()
            .unwrap();
        assert_eq!(t.begin(&changed), Err(Failure::Stale));
        let cut = t.pending_window().unwrap().unwrap().clone();
        assert_eq!(cut, prior);
        let pieces: Vec<_> = (2..=4)
            .map(|i| d[1].export(&cut, i, false).unwrap())
            .collect();
        assert_eq!(t.install_run(&pieces).unwrap(), *cut.through());
        assert_eq!(t.pending_window().unwrap(), None);
        let w = Window::prefix(d.each_ref(), t.base().unwrap(), 0, ROOM, u64::MAX)
            .unwrap()
            .unwrap();
        assert_eq!(w.through(), &d[1].state.head);
    });
}

#[test]
fn only_a_complete_checked_run_can_change_the_frontier() {
    cohort(Layout::Striped, |_, _, d, mut t, p| {
        let original = t.snapshot().unwrap();
        let mut bad = p.clone();
        bad.swap(2, 3);
        assert_eq!(t.install_run(&bad), Err(Failure::Stale));
        bad = p.clone();
        bad[3].record.command.request.id += 1;
        assert_eq!(t.install_run(&bad), Err(Failure::Corrupt));
        let mut extra = p.clone();
        extra.push(p[3].clone());
        assert_eq!(t.install_run(&extra), Err(Failure::Limit));
        assert_eq!(t.install_run(&[]), Err(Failure::Limit));
        let mut small = Capacity {
            available_bytes: 500,
            incoming_bytes: 0,
            ..ROOM
        }
        .reserve(0)
        .unwrap();
        assert_eq!(small.install(&mut t, &p), Err(Failure::Limit));
        assert_eq!(t.snapshot().unwrap().ledger, original.ledger);
        assert_eq!(t.snapshot().unwrap().bodies, 0);
        let mut grant = ROOM.reserve(0).unwrap();
        assert_eq!(grant.install(&mut t, &p).unwrap(), d[1].state.head);
        assert_eq!(grant.remaining().1.decisions, 0);
        assert_eq!(grant.install(&mut t, &p), Err(Failure::Limit));
        assert_eq!(t.snapshot().unwrap().work.votes, 0);
        assert_eq!(t.snapshot().unwrap().work.copied, 4);
    });
}

#[test]
fn durable_side_writes_are_never_an_implicit_seal() {
    for layout in [Layout::Inline, Layout::Striped] {
        for sealed in [false, true] {
            cohort(layout, |root, cfg, mut d, mut t, p| {
                let w = t.window.clone().unwrap();
                let mut cursor = t.base().unwrap().head;
                let rows = p
                    .iter()
                    .map(|piece| {
                        cursor = w.verify(piece, &cursor).unwrap();
                        (&piece.record, cursor.clone(), None)
                    })
                    .collect::<Vec<_>>();
                let result = t.node.install_records(
                    &rows,
                    |after| {
                        if after == sealed {
                            Err(Failure::Unknown)
                        } else {
                            Ok(())
                        }
                    },
                    None,
                );
                assert_eq!(result, Err(Failure::Unknown));
                assert_eq!(t.base(), Err(Failure::Unavailable));
                drop(t);
                let path = root.join("learner");
                let mut t = Learner::open(&path, cfg).unwrap();
                let snap = t.snapshot().unwrap();
                let at = if sealed { 4 } else { 0 };
                assert_eq!((snap.head.slot, snap.work.replayed), (at, at));
                assert_eq!(snap.bodies > 0, layout == Layout::Striped);
                if !sealed {
                    assert!(matches!(
                        t.node
                            .handle(Packet {
                                config: cfg,
                                member: 3,
                                term: 1,
                                call: Call::Fetch(1)
                            })
                            .value,
                        Err(Failure::Stale)
                    ));
                    t.install_run(&p).unwrap();
                    assert_eq!(t.snapshot().unwrap().bodies, snap.bodies);
                }
                let (new_config, voter) = promote(d.each_mut(), t).unwrap();
                drop(voter);
                let mut v = Replica::open(&path, new_config, 0).unwrap();
                let mut ask = |call| {
                    v.handle(Packet {
                        member: 0,
                        config: new_config,
                        term: 1,
                        call,
                    })
                    .value
                    .unwrap()
                };
                ask(Call::Promise);
                for (i, piece) in p.iter().enumerate() {
                    let Value::Record(record) = ask(Call::Fetch(i as u64 + 1)) else {
                        panic!("striped command")
                    };
                    assert_eq!(record.command, piece.record.command);
                }
            });
        }
    }
}

#[test]
fn interrupted_grouped_catalog_cannot_advance_until_replay() {
    cohort(
        Layout::Inline,
        |root, cfg, mut donors, mut learner, pieces| {
            let mut visited = vec![];
            let failed = learner.install_pieces(
                &pieces,
                false,
                Some(&mut |index| {
                    visited.push(index);
                    Err(crate::Error::Invalid("lost learner barrier"))
                }),
            );
            assert!(failed.is_err());
            assert_eq!(visited, [3]);
            assert_eq!(learner.base(), Err(Failure::Unavailable));
            assert!(promote(donors.each_mut(), learner).is_err());
            let reopened = Learner::open(&root.join("learner"), cfg).unwrap();
            let snapshot = reopened.snapshot().unwrap();
            assert_eq!((snapshot.head.slot, snapshot.work.replayed), (4, 4));
            assert_eq!(snapshot.work.votes, 0);
            assert!(reopened.pending_window().unwrap().is_none());
            promote(donors.each_mut(), reopened).unwrap();
        },
    );
}

#[test]
fn learner_group_is_checked_before_sealing_and_leaves_no_volatile_tail() {
    cohort(
        Layout::Inline,
        |root, cfg, mut donors, mut learner, pieces| {
            let mut bad = pieces.clone();
            bad[3].record.command.request.id += 1;
            let ledger = learner.snapshot().unwrap().ledger;
            assert_eq!(learner.install_grouped(&bad), Err(Failure::Corrupt));
            assert_eq!(learner.snapshot().unwrap().ledger, ledger);
            let (head, work) = learner.install_grouped(&pieces).unwrap();
            assert_eq!((head.slot, work.catalog_commits, work.positions), (4, 1, 4));
            assert_eq!(learner.install_grouped(&pieces), Err(Failure::Stale));
            drop(learner);
            let reopened = Learner::open(&root.join("learner"), cfg).unwrap();
            assert_eq!(reopened.snapshot().unwrap().work.replayed, 0);
            let (_, mut member) = promote(donors.each_mut(), reopened).unwrap();
            member.use_publication(Publication::Grouped).unwrap();
            assert_eq!(member.projection().unwrap().durable, 4);
        },
    );
}

#[test]
fn missing_stripe_rejects_a_current_projection_after_promotion() {
    cohort(Layout::Striped, |root, _, mut d, mut t, p| {
        t.install_run(&p).unwrap();
        let (next, v) = promote(d.each_mut(), t).unwrap();
        drop(v);
        let path = root.join("learner");
        std::fs::remove_dir_all(path.join("data/x")).unwrap();
        assert!(Replica::open(&path, next, 0).is_err());
    });
}

#[test]
fn copying_a_common_prefix_confers_no_right_to_promote_it() {
    cohort(Layout::Inline, |root, cfg, mut d, t, _| {
        drop(t);
        let fresh = bootstrap_with(&root.join("foreign"), [1, 2, 3], Layout::Inline).unwrap();
        let foreign = Learner::open(&root.join("foreign/learner"), fresh).unwrap();
        assert!(matches!(
            Window::prefix(d.each_ref(), foreign.base().unwrap(), 0, ROOM, 3),
            Err(Failure::Stale)
        ));
        let mut t = Learner::open(&root.join("learner"), cfg).unwrap();
        let w = t.window.as_ref().unwrap();
        let first: Vec<_> = (1..=4).map(|i| d[0].export(w, i, false).unwrap()).collect();
        t.install_run(&first).unwrap();
        assert!(
            Window::prefix(d.each_ref(), t.base().unwrap(), 0, ROOM, u64::MAX)
                .unwrap()
                .is_none()
        );
        let mut d = fill(cfg, d, 2, 6);
        let window = Window::prefix(d.each_ref(), t.base().unwrap(), 0, ROOM, u64::MAX)
            .unwrap()
            .unwrap();
        assert_eq!(window.through().slot, 8);
        t.begin(&window).unwrap();
        let p: Vec<_> = (5..=8)
            .map(|i| d[1].export(&window, i, false).unwrap())
            .collect();
        t.install_run(&p).unwrap();
        assert!(matches!(promote(d.each_mut(), t), Err(Failure::Unknown)));
    });
}
