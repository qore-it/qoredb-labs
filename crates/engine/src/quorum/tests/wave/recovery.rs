use super::*;

struct Damage<'a>(&'a TestNet, &'a Path);

impl Network for Damage<'_> {
    fn send(&self, id: u8, packet: &Packet) -> Option<Response> {
        self.0.send(id, packet)
    }

    fn boundary(&self, phase: Boundary) {
        use std::os::unix::fs::FileExt;
        if phase != Boundary::Accepted {
            return;
        }
        for (i, node) in self.0.peers.iter().enumerate() {
            let n = node.lock().unwrap();
            let id = &n.last_wave().unwrap().catalog;
            let path = self
                .1
                .join(i.to_string())
                .join(format!("view-{id}"))
                .join(crate::STORE_FILE);
            let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
            file.write_all_at(b"changed", 0).unwrap();
            file.set_modified(std::time::SystemTime::UNIX_EPOCH)
                .unwrap();
        }
    }
}

#[test]
fn changing_a_private_file_after_voting_withholds_ack_but_not_recovery() {
    fixture(|cfg, net, root| {
        carry(&net);
        let mut l = Leader::elect(cfg, 1, Damage(&net, root)).unwrap();
        let mut t = l.begin(0, 0, 17).unwrap();
        t.put(7, 10, "committed").unwrap();
        let group = vec![t];
        let mut train = l.stage_waves(std::slice::from_ref(&group)).unwrap();
        assert_eq!(l.publish_wave(&mut train), Err(Failure::Unknown));
        assert_eq!(l.read(0, Read::At(0, 1)), Err(Failure::Unknown));
        drop(l);
        drop(net);
        let mut after = Leader::elect(cfg, 2, restart(cfg, root)).unwrap();
        assert_eq!(after.head().slot, 1);
        let retry = after.certify(Mode::Ordered, &group).unwrap();
        assert_eq!(retry.reused, [true]);
        assert_eq!(retry.outcomes[0].verdict, Verdict::Committed);
    });
}

#[test]
fn private_branch_and_erasure_survive_catalog_selection_and_restart() {
    fixture(|cfg, net, root| {
        carry(&net);
        let mut leader = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut fork = write(view(&leader), 1);
        fork.request.action = Action::Fork { child: 1, owner: 5 };
        leader.commit(&fork).unwrap();
        flush(&net);
        let mut t = leader.begin(5, 1, 2).unwrap();
        t.put(10, 3, "island").unwrap();
        let mut follow = leader.begin(5, 1, 3).unwrap();
        follow.put(10, 5, "stale").unwrap();
        let mut train = leader.stage_waves(&[vec![t], vec![follow]]).unwrap();
        leader.publish_wave(&mut train).unwrap();
        leader.await_wave(&train).unwrap();
        let Answer::View(then) = leader.read(5, Read::View(1, None)).unwrap() else {
            panic!()
        };
        let read = |v| Read::Point(v, 10, Select::Latest);
        assert!(leader.read(0, read(then.clone())).is_err());
        let Answer::Point(p) = leader.read(0, read(view(&leader))).unwrap() else {
            panic!()
        };
        assert!(p.document.is_none());
        let Answer::Point(p) = leader.read(5, read(then.clone())).unwrap() else {
            panic!()
        };
        assert_eq!(p.document.unwrap().edit, Edit::Put("island".into()));
        let mut rule = write(view(&leader), 4);
        rule.request.action = Action::Policy(branches::Rule::Erase(10));
        leader.commit(&rule).unwrap();
        assert_eq!(leader.publish_wave(&mut train), Err(Failure::Stale));
        flush(&net);
        drop(leader);
        drop(net);
        let after = Leader::elect(cfg, 2, restart(cfg, root)).unwrap();
        assert_eq!(after.head().slot, 3);
        assert!(after.read(5, read(then)).is_err());
        let Answer::View(old) = after.read(5, Read::At(1, 2)).unwrap() else {
            panic!()
        };
        let Answer::Point(p) = after.read(5, read(old)).unwrap() else {
            panic!()
        };
        assert_eq!(p.document.unwrap().edit, Edit::Erased);
    });
}

fn flush(net: &TestNet) {
    for n in net.peers.iter() {
        n.lock().unwrap().flush_projection().unwrap();
    }
}

#[test]
fn replacement_copies_the_selected_catalog_not_the_seed_or_abandoned_tip() {
    fixture(|cfg, net, root| {
        carry(&net);
        let mut leader = Leader::elect(cfg, 1, net.clone()).unwrap();
        let windows = groups(&leader);
        let mut train = leader.stage_waves(&windows).unwrap();
        let first = leader.publish_wave(&mut train).unwrap();
        leader.await_wave(&train).unwrap();
        flush(&net);
        let tip = leader.head().clone();
        drop(leader);
        drop(net);

        let target = root.join("2");
        std::fs::remove_dir_all(&target).unwrap();
        let r = replace(
            cfg,
            [(0, &root.join("0")), (1, &root.join("1"))],
            2,
            &target,
            &root.join("copies"),
        )
        .unwrap();
        assert_eq!((r.head, r.stores), (tip.clone(), 4));
        assert_eq!(r.config.generation, cfg.generation + 1);
        assert!(!target.join("view").exists());
        let mut net = restart(r.config, root);
        net.mask = 6;
        let mut again = Leader::elect(r.config, 1, net).unwrap();
        assert_eq!(again.head(), &tip);
        assert_eq!(again.await_wave(&train), Err(Failure::Stale));
        assert!(again.read(0, Read::At(0, 9)).is_err());
        let retried = again.certify(Mode::Ordered, &windows[0][..4]).unwrap();
        assert_eq!(retried.reused, [true; 4]);
        assert_eq!(retried.outcomes, first.outcomes[..4]);
        let mut rest = again.stage_waves(&windows[1..]).unwrap();
        assert_eq!(
            again.publish_wave(&mut rest).unwrap().outcomes[0].verdict,
            Verdict::Conflict
        );
        assert_eq!(again.head().slot, 16);
    });
}

#[test]
fn recovery_can_replay_a_regular_suffix_over_an_installed_wave() {
    fixture(|cfg, net, root| {
        carry(&net);
        let mut leader = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut t = leader.begin(0, 0, 1).unwrap();
        t.put(1, 5, "private").unwrap();
        let mut train = leader.stage_waves(&[vec![t]]).unwrap();
        leader.publish_wave(&mut train).unwrap();
        let mut txs = vec![];
        for i in 2..=9u8 {
            let mut t = leader.begin(0, 0, i.into()).unwrap();
            for key in [i, i + 20, i + 128, i + 148] {
                t.put(key, 10, &"z".repeat(472)).unwrap();
            }
            txs.push(t);
        }
        for chunk in txs.chunks(4) {
            leader.certify(Mode::Ordered, chunk).unwrap();
        }
        let tip = leader.head().clone();
        drop(leader);
        drop(net);
        let net = restart(cfg, root);
        for n in net.peers.iter() {
            let state = n.lock().unwrap().snapshot().unwrap();
            assert_eq!(
                (
                    state.head.slot,
                    state.work.replayed,
                    state.pending.unwrap().slot
                ),
                (5, 4, 9)
            );
        }
        let mut again = Leader::elect(cfg, 2, net.clone()).unwrap();
        assert_eq!(again.head(), &tip);
        assert_eq!(view(&again).cut.through, 9);
        flush(&net);
        for chunk in txs.chunks(4) {
            assert_eq!(
                again.certify(Mode::Ordered, chunk).unwrap().reused,
                [true; 4]
            );
        }
        let mut t = again.begin(0, 0, 10).unwrap();
        t.put(1, 11, "after").unwrap();
        let mut train = again.stage_waves(&[vec![t]]).unwrap();
        again.publish_wave(&mut train).unwrap();
        assert_eq!(view(&again).cut.through, 10);
    });
}

#[test]
fn missed_waves_do_not_let_a_lagging_survivor_overrun_the_catchup_bound() {
    fixture(|cfg, net, root| {
        carry(&net);
        let mut leader = Leader::elect(
            cfg,
            1,
            TestNet {
                mask: 3,
                ..net.clone()
            },
        )
        .unwrap();
        let mut train = leader.stage_waves(&groups(&leader)).unwrap();
        leader.publish_wave(&mut train).unwrap();
        leader.publish_wave(&mut train).unwrap();
        let tip = leader.head().clone();
        drop(leader);
        drop(net);
        let net = restart(cfg, root);
        assert!(matches!(
            Leader::elect(
                cfg,
                2,
                TestNet {
                    mask: 5,
                    ..net.clone()
                }
            ),
            Err(Failure::Limit)
        ));
        let leader = Leader::elect(cfg, 3, net).unwrap();
        assert_eq!(leader.head(), &tip);
        assert_eq!(view(&leader).cut.through, 16);
    });
}
