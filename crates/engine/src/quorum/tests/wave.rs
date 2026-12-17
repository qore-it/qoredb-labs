use super::*;

mod recovery;

fn carry(net: &TestNet) {
    for peer in net.peers.iter() {
        peer.lock().unwrap().use_closure(Closure::Carry).unwrap();
    }
}

#[test]
fn retaining_retired_handles_has_a_hard_cap_and_no_recovery_credit() {
    fixture(|cfg, net, _| {
        carry(&net);
        for n in net.peers.iter() {
            n.lock().unwrap().retire_waves_on_flush(true).unwrap();
        }
        let mut leader = Leader::elect(cfg, 1, net.clone()).unwrap();
        for id in 1..=5 {
            let mut t = leader.begin(0, 0, id).unwrap();
            t.put(1, id as i64, "fresh").unwrap();
            let mut q = leader.stage_waves(&[vec![t]]).unwrap();
            leader.publish_wave(&mut q).unwrap();
            for n in net.peers.iter() {
                let n = n.lock().unwrap();
                let (held, closed, _) = n.wave_retirement();
                assert_eq!(held as u64 + closed, id);
                assert!(held <= 3);
                assert_eq!(n.closure().unwrap().debt, 1);
                assert_eq!(n.projection().unwrap().debt, 0);
            }
        }
        for n in net.peers.iter() {
            let mut n = n.lock().unwrap();
            n.flush_projection().unwrap();
            let (held, closed, _) = n.wave_retirement();
            assert_eq!((held, closed), (0, 5));
        }
    });
}

#[test]
fn replacing_a_prepared_catalog_cannot_publish_the_private_prefix() {
    fixture(|cfg, net, root| {
        carry(&net);
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut train = l.stage_waves(&groups(&l)[..1]).unwrap();
        l.await_wave(&train).unwrap();
        for id in 0..3 {
            let peer = root.join(id.to_string());
            let catalog = std::fs::read_dir(&peer)
                .unwrap()
                .flatten()
                .find(|e| e.file_name().to_string_lossy().starts_with("view-"))
                .unwrap()
                .path();
            let path = catalog.join(crate::STORE_FILE);
            std::fs::rename(&path, catalog.join("old")).unwrap();
            std::fs::copy(peer.join("view").join(crate::STORE_FILE), &path).unwrap();
        }
        assert_eq!(l.publish_wave(&mut train), Err(Failure::Unknown));
        assert!(
            net.peers
                .iter()
                .all(|n| n.lock().unwrap().snapshot().unwrap().work.votes == 0)
        );
        drop(l);
        drop(net);
        let reopened = Leader::elect(cfg, 2, restart(cfg, root)).unwrap();
        assert_eq!(reopened.head().slot, 0);
    });
}

#[test]
fn a_missing_selected_catalog_is_not_replaced_by_an_older_or_later_cut() {
    fixture(|cfg, net, root| {
        carry(&net);
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut train = l.stage_waves(&groups(&l)).unwrap();
        l.publish_wave(&mut train).unwrap();
        for peer in net.peers.iter() {
            let mut n = peer.lock().unwrap();
            let unused = n.abandon_waves().unwrap();
            assert_eq!(unused.len(), 2);
            assert_eq!(unused[1].pin.through, 24);
            n.flush_projection().unwrap();
        }
        let id = net.peers[0]
            .lock()
            .unwrap()
            .state
            .catalog
            .as_ref()
            .unwrap()
            .id
            .clone();
        drop(l);
        drop(net);
        let peer = root.join("0");
        std::fs::rename(peer.join(format!("view-{id}")), peer.join("lost")).unwrap();
        assert!(Replica::open(&peer, cfg, 0).is_err());
        assert_eq!(
            Replica::open(&root.join("1"), cfg, 1)
                .unwrap()
                .snapshot()
                .unwrap()
                .head
                .slot,
            8
        );
    });
}

fn groups(l: &Leader<TestNet>) -> Vec<Vec<Transaction>> {
    (0..3)
        .map(|i| {
            (0..8)
                .map(|j| {
                    let mut tx = l.begin(0, 0, 100 + 8 * i + j).unwrap();
                    if j == 0 {
                        l.range(&mut tx, 10, 12, Select::Latest).unwrap();
                        tx.put(11, 3, "island").unwrap();
                    } else if j == 1 {
                        tx.insert(20, 10, "gate").unwrap();
                    } else if j == 2 {
                        l.point(&mut tx, 11, Select::Effective(1)).unwrap();
                    } else {
                        tx.put((j + 32 + 8 * i) as u8, 4, "open").unwrap();
                    }
                    tx
                })
                .collect()
        })
        .collect()
}

fn restart(cfg: Config, root: &Path) -> TestNet {
    let peers = std::array::from_fn(|i| {
        Mutex::new(Replica::open(&root.join(i.to_string()), cfg, i as u8).unwrap())
    });
    let n = TestNet {
        peers: Arc::new(peers),
        mask: 7,
        accept: 7,
        learn: 7,
    };
    carry(&n);
    n
}

#[test]
fn only_selected_windows_advance_the_public_cut_and_the_last_vote_bounds_takeover() {
    fixture(|cfg, net, root| {
        carry(&net);
        let mut leader = Leader::elect(cfg, 1, net.clone()).unwrap();
        let windows = groups(&leader);
        let mut train = leader.stage_waves(&windows).unwrap();
        let mut expected = vec![];
        for (i, group) in windows.iter().enumerate() {
            leader.await_wave(&train).unwrap();
            let before = 8 * i as u64;
            assert_eq!(leader.head().slot, before);
            assert!(leader.read(0, Read::At(0, before + 1)).is_err());
            let Answer::Feed(early) = leader.read(0, Read::Feed(view(&leader), None, 32)).unwrap()
            else {
                panic!()
            };
            assert_eq!(early.items.len(), if i == 0 { 0 } else { 2 + 5 * i });
            let batch = leader.publish_wave(&mut train).unwrap();
            assert_eq!(
                batch.outcomes[0].verdict,
                if i == 0 {
                    Verdict::Committed
                } else {
                    Verdict::Conflict
                }
            );
            assert_eq!(
                batch.outcomes[1].verdict,
                if i == 0 {
                    Verdict::Committed
                } else {
                    Verdict::Exists
                }
            );
            assert_eq!(batch.outcomes[2].verdict, Verdict::ReadOnly);
            for p in net.peers.iter() {
                let p = p.lock().unwrap();
                let c = p.closure().unwrap();
                assert_eq!(
                    (c.durable.slot, c.debt, c.work.folds),
                    (before, 8, i as u64)
                );
                let projection = p.projection().unwrap();
                assert_eq!((projection.durable, projection.debt), (before + 8, 0));
                assert_eq!(p.cut_work().checked_frames, 1);
                assert_eq!(p.cut_work().resolved, 0);
            }
            for (txs, decisions) in group.chunks(4).zip(batch.outcomes.chunks(4)) {
                let retry = leader.certify(Mode::Ordered, txs).unwrap();
                assert_eq!(retry.reused, [true; 4]);
                assert_eq!(retry.outcomes, decisions);
            }
            expected.extend(batch.outcomes);
        }
        assert_eq!(leader.publish_wave(&mut train), Err(Failure::Stale));
        let head = leader.head().clone();
        drop(leader);
        drop(net);
        let peers = restart(cfg, root);
        for peer in peers.peers.iter() {
            let s = peer.lock().unwrap().snapshot().unwrap();
            assert_eq!(
                (s.head.slot, s.pending.unwrap().slot, s.work.replayed),
                (16, 24, 0)
            );
        }
        let mut elected = Leader::elect(cfg, 2, peers.clone()).unwrap();
        assert_eq!(elected.head(), &head);
        for (group, decisions) in windows.iter().zip(expected.chunks(8)) {
            for (txs, answers) in group.chunks(4).zip(decisions.chunks(4)) {
                let retry = elected.certify(Mode::Ordered, txs).unwrap();
                assert_eq!(retry.reused, [true; 4]);
                assert_eq!(retry.outcomes, answers);
            }
        }
        for peer in peers.peers.iter() {
            peer.lock().unwrap().flush_projection().unwrap();
        }
        let cmd = write(view(&elected), 800);
        assert_eq!(elected.commit(&cmd).unwrap().sequence, 25);
        for peer in peers.peers.iter() {
            peer.lock().unwrap().flush_projection().unwrap();
        }
        drop(elected);
        drop(peers);
        let again = Leader::elect(cfg, 3, restart(cfg, root)).unwrap();
        assert_eq!(again.head().slot, 25);
    });
}

#[test]
fn a_new_parent_revokes_private_successors_without_reserving_request_ids() {
    fixture(|cfg, net, _| {
        carry(&net);
        let mut leader = Leader::elect(cfg, 1, net.clone()).unwrap();
        let windows = groups(&leader);
        let mut train = leader.stage_waves(&windows).unwrap();
        leader.await_wave(&train).unwrap();
        let replacement = write(view(&leader), 100);
        leader.commit(&replacement).unwrap();
        assert_eq!(leader.publish_wave(&mut train), Err(Failure::Stale));
        let mut current = Leader::elect(cfg, 2, net).unwrap();
        assert_eq!(current.commit(&replacement).unwrap().sequence, 1);
        assert_eq!(current.head().slot, 1);
        assert_eq!(current.await_wave(&train), Err(Failure::Stale));
        assert!(current.read(0, Read::At(0, 2)).is_err());
    });
}

#[test]
fn a_single_acceptance_is_adopted_without_the_private_copy() {
    fixture(|cfg, net, _| {
        carry(&net);
        let mut leader = Leader::elect(
            cfg,
            1,
            TestNet {
                mask: 3,
                accept: 1,
                ..net.clone()
            },
        )
        .unwrap();
        let windows = groups(&leader);
        let mut train = leader.stage_waves(&windows).unwrap();
        assert_eq!(leader.publish_wave(&mut train), Err(Failure::Unknown));
        assert_eq!(leader.read(0, Read::At(0, 0)), Err(Failure::Unknown));
        assert_eq!(leader.publish_wave(&mut train), Err(Failure::Unknown));
        let mut again = Leader::elect(cfg, 2, TestNet { mask: 5, ..net }).unwrap();
        assert_eq!(again.head().slot, 8);
        let retry = again.certify(Mode::Ordered, &windows[0][..4]).unwrap();
        assert_eq!(retry.reused, [true; 4]);
        assert!(again.read(0, Read::At(0, 9)).is_err());
    });
}

#[test]
fn delayed_client_can_choose_a_successor_only_after_the_first_reply() {
    fixture(|cfg, net, _| {
        carry(&net);
        let mut leader = Leader::elect(cfg, 1, net.clone()).unwrap();
        let windows = groups(&leader);
        assert!(matches!(leader.stage_waves(&[]), Err(Failure::Limit)));
        assert!(matches!(leader.stage_waves(&[vec![]]), Err(Failure::Limit)));
        let mut too_many = windows.clone();
        too_many.push(windows[0].clone());
        assert!(matches!(leader.stage_waves(&too_many), Err(Failure::Limit)));
        assert!(matches!(
            leader.stage_waves(&[windows[0].clone(), windows[0].clone()]),
            Err(Failure::Invalid)
        ));
        let mut train = leader.stage_waves(&windows[..1]).unwrap();
        leader.publish_wave(&mut train).unwrap();
        let mut follow = leader.begin(0, 0, 900).unwrap();
        let value = leader
            .point(&mut follow, 11, Select::Latest)
            .unwrap()
            .document
            .unwrap();
        follow.put(77, 1, value.edit.text().unwrap()).unwrap();
        let mut train = leader.stage_waves(&[vec![follow]]).unwrap();
        leader.publish_wave(&mut train).unwrap();
        let Answer::Hits(hits) = leader
            .read(
                0,
                Read::Page(
                    view(&leader),
                    Query {
                        start: 0,
                        end: 90,
                        select: Select::Latest,
                        text: Some("island".into()),
                    },
                    None,
                    8,
                ),
            )
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(
            hits.items.iter().map(|h| h.doc.key).collect::<Vec<_>>(),
            [11, 77]
        );
        let old = leader.read(0, Read::At(0, 8)).unwrap();
        let Answer::View(old) = old else { panic!() };
        let Answer::Point(p) = leader
            .read(0, Read::Point(old, 77, Select::Latest))
            .unwrap()
        else {
            panic!()
        };
        assert!(p.document.is_none());
    });
}
