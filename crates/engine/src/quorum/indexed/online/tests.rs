use super::*;
use crate::quorum::tests::{TestNet, fixture};
use branches::{Action, Edit, Rule, Write};

fn setup(net: &TestNet) {
    for (i, node) in net.peers.iter().enumerate() {
        let mut r = node.lock().unwrap();
        r.use_closure(Closure::Carry).unwrap();
        if i != 2 {
            r.enable_online_index(Serving::Index).unwrap();
        }
    }
}

fn flush(net: &TestNet) {
    for n in net.peers.iter() {
        n.lock().unwrap().flush_projection().unwrap();
    }
}

fn view(l: &Leader<TestNet>) -> View {
    let Answer::View(v) = l.read(0, Read::View(0, None)).unwrap() else {
        panic!("view")
    };
    v
}

fn group<N: Network>(l: &Leader<N>, start: u8, id: u64) -> Vec<Transaction> {
    (0..8)
        .map(|i| {
            let mut t = l.begin(0, 0, id + u64::from(i)).unwrap();
            if i == 0 {
                l.point(&mut t, 1, Select::Latest).unwrap();
            }
            t.put(start + i, 10, &format!("input-{}", id + u64::from(i)))
                .unwrap();
            t
        })
        .collect()
}

fn command(l: &Leader<TestNet>, action: Action) -> Command {
    Command {
        actor: 0,
        request: Request {
            id: 200,
            base: view(l),
            action,
        },
    }
}

fn write() -> Action {
    Action::Update(vec![Write {
        key: 1,
        time: 4,
        edit: Edit::Put("intervening".into()),
    }])
}

#[test]
fn same_early_input_cannot_predict_the_final_predecessor() {
    use std::{
        fs,
        sync::{Arc, Mutex},
    };
    fn duplicate(src: &Path, dst: &Path) {
        fs::create_dir(dst).unwrap();
        for item in fs::read_dir(src).unwrap() {
            let item = item.unwrap();
            let target = dst.join(item.file_name());
            let kind = item.file_type().unwrap();
            if kind.is_dir() {
                duplicate(&item.path(), &target)
            } else {
                assert!(kind.is_file());
                fs::copy(item.path(), target).unwrap();
            }
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("base");
    let changed = tmp.path().join("changed");
    let cfg = bootstrap(&base, Design::Complete, [0, 1, 2]).unwrap();
    duplicate(&base, &changed);
    let choose = |root: &Path, race: bool| {
        let peers = std::array::from_fn(|id| {
            Mutex::new(Replica::open(&root.join(id.to_string()), cfg, id as u8).unwrap())
        });
        let net = TestNet {
            peers: Arc::new(peers),
            mask: 3,
            accept: 7,
            learn: 7,
        };
        setup(&net);
        let mut leader = Leader::elect(cfg, 1, net.clone()).unwrap();
        let input = group(&leader, 10, 1);
        let first = leader.prepare_cut(CutMode::InlineSeal, &input).unwrap();
        let digest = {
            let a = net.peers[0].lock().unwrap();
            let i = a.online.as_ref().unwrap();
            assert!(i.accepted.is_none() && i.selected.is_empty());
            i.offered.as_ref().unwrap().body.digest.clone()
        };
        let mut early = leader.begin(0, 0, 97).unwrap();
        assert!(
            leader
                .point(&mut early, 10, Select::Latest)
                .unwrap()
                .document
                .is_none()
        );
        let early_verdict = leader.read(0, Read::View(0, None)).unwrap();
        assert!(matches!(early_verdict,Answer::View(v) if v.cut.through==0));
        if race {
            leader.commit(&command(&leader, write())).unwrap();
            flush(&net);
        }
        let selected = leader.publish_cut(first).unwrap();
        assert_eq!(net.peers[0].lock().unwrap().online.is_none(), race);
        let mut t = leader.begin(0, 0, 98).unwrap();
        assert_eq!(
            leader
                .point(&mut t, 10, Select::Latest)
                .unwrap()
                .document
                .is_none(),
            race
        );
        assert!(
            leader
                .point(&mut t, 11, Select::Latest)
                .unwrap()
                .document
                .is_some()
        );
        (
            digest,
            selected.outcomes[0].verdict,
            selected.outcomes[0].receipt.sequence,
        )
    };
    let (first, verdict, pos) = choose(&base, false);
    let (second, changed_verdict, new_pos) = choose(&changed, true);
    assert_eq!(first, second);
    assert_eq!((verdict, pos), (Verdict::Committed, 1));
    assert_eq!((changed_verdict, new_pos), (Verdict::Conflict, 2));
}

#[test]
fn clean_prefix_routes_temporal_point_and_follow_but_not_a_forged_cut() {
    fixture(|cfg, net, _| {
        setup(&net);
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let at_zero = view(&l);
        let inputs = group(&l, 10, 1);
        let prepared = l.prepare_cut(CutMode::InlineSeal, &inputs).unwrap();
        let selected = l.publish_cut(prepared).unwrap();
        assert_eq!(selected.outcomes[0].verdict, Verdict::Committed);
        let end = view(&l);
        let answer = |v: View, sel| l.read(0, Read::Point(v, 10, sel));
        assert!(
            matches!(answer(end.clone(),Select::Effective(9)),Ok(Answer::Point(p)) if p.document.is_none())
        );
        assert!(
            matches!(answer(end.clone(),Select::Latest),Ok(Answer::Point(p)) if p.document.as_ref().unwrap().id.transaction==1)
        );
        assert!(
            matches!(answer(at_zero.clone(),Select::Latest),Ok(Answer::Point(p)) if p.document.is_none())
        );
        let mut forged = end.clone();
        forged.cut.commitment = "00".repeat(32);
        assert!(answer(forged, Select::Latest).is_err());
        assert!(
            l.read(3, Read::Point(end.clone(), 10, Select::Latest))
                .is_err()
        );
        let Answer::Feed(feed) = l
            .read(0, Read::Follow(at_zero.clone(), end.clone(), 8))
            .unwrap()
        else {
            panic!("follow")
        };
        assert_eq!(feed.items.len(), 8);
        let Answer::Feed(short) = l.read(0, Read::Follow(at_zero, end, 3)).unwrap() else {
            panic!("short")
        };
        assert_eq!(short.items.len(), 3);
        assert!(short.next.is_some());
        {
            let node = net.peers[0].lock().unwrap();
            let stamp = &node.online.as_ref().unwrap().selected[0].stamp;
            assert_eq!((stamp.points, stamp.follows), (2, 1));
            assert!(stamp.point_bytes > 0 && stamp.follow_bytes > stamp.point_bytes);
        }
        flush(&net);
        for set in inputs.chunks(4) {
            assert_eq!(l.certify(Mode::Ordered, set).unwrap().reused, [true; 4]);
        }
        let mut changed = inputs[0].clone();
        changed.put(63, 1, "different").unwrap();
        assert_eq!(
            l.certify(Mode::Ordered, &[changed]),
            Err(Failure::Rejected(branches::Error::Mismatch))
        );
    })
}

#[test]
fn no_tentative_index_after_lost_acceptance_or_learning() {
    for (accept, learn, applied) in [(1, 7, false), (3, 0, false), (3, 1, true)] {
        fixture(|cfg, net, _| {
            setup(&net);
            let mut l = Leader::elect(
                cfg,
                1,
                TestNet {
                    mask: 3,
                    accept,
                    learn,
                    ..net.clone()
                },
            )
            .unwrap();
            let inputs = group(&l, 20, 1);
            let cut = l.prepare_cut(CutMode::InlineSeal, &inputs).unwrap();
            assert_eq!(l.publish_cut(cut), Err(Failure::Unknown));
            assert_eq!(l.read(0, Read::View(0, None)), Err(Failure::Unknown));
            {
                let a = net.peers[0].lock().unwrap();
                let live = a.online.as_ref().unwrap();
                assert_eq!(live.accepted.is_some(), !applied);
                assert_eq!(live.selected.len(), usize::from(applied));
                assert_eq!(live.anchor.tip.slot, if applied { 8 } else { 0 });
            }
            let mut recovered = Leader::elect(
                cfg,
                2,
                TestNet {
                    mask: 5,
                    ..net.clone()
                },
            )
            .unwrap();
            assert_eq!(recovered.head().slot, 8);
            assert!(net.peers[0].lock().unwrap().online.is_none());
            for retry in inputs.chunks(4) {
                assert_eq!(
                    recovered.certify(Mode::Ordered, retry).unwrap().reused,
                    [true; 4]
                );
            }
        })
    }
}

#[test]
fn changed_policy_and_erasure_retire_both_pending_and_selected_bytes() {
    for rule in [Rule::Deny(10, true), Rule::Erase(10)] {
        fixture(|cfg, net, _| {
            setup(&net);
            let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
            let held = l
                .prepare_cut(CutMode::InlineSeal, &group(&l, 10, 1))
                .unwrap();
            l.publish_cut(held).unwrap();
            flush(&net);
            let later = l
                .prepare_cut(CutMode::InlineSeal, &group(&l, 40, 11))
                .unwrap();
            let mut earlier = l.begin(0, 0, 39).unwrap();
            l.commit(&command(&l, Action::Policy(rule))).unwrap();
            flush(&net);
            assert_eq!(l.publish_cut(later), Err(Failure::Stale));
            assert!(net.peers[0].lock().unwrap().online.is_none());
            assert!(l.point(&mut earlier, 10, Select::Latest).is_err());
            let mut current = l.begin(0, 0, 43).unwrap();
            assert!(matches!(
                l.point(&mut current, 10, Select::Latest),
                Err(Failure::Rejected(
                    branches::Error::Erased | branches::Error::Forbidden
                ))
            ));
        });
    }
}

#[test]
fn overwritten_key_retires_the_directory_instead_of_serving_old_data() {
    fixture(|cfg, net, _| {
        setup(&net);
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        for id in [1, 21] {
            let cut = l
                .prepare_cut(CutMode::InlineSeal, &group(&l, 10, id))
                .unwrap();
            l.publish_cut(cut).unwrap();
            flush(&net);
        }
        assert!(net.peers[0].lock().unwrap().online.is_none());
        let mut t = l.begin(0, 0, 99).unwrap();
        let doc = l
            .point(&mut t, 10, Select::Latest)
            .unwrap()
            .document
            .unwrap();
        assert_eq!(doc.id.transaction, 9);
        assert!(doc.previous.is_some());
    })
}

#[test]
fn damaged_selected_input_is_neither_absence_nor_a_fallback_hit() {
    for truncate in [false, true] {
        fixture(|cfg, net, _| {
            setup(&net);
            let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
            let cut = l
                .prepare_cut(CutMode::InlineSeal, &group(&l, 10, 1))
                .unwrap();
            l.publish_cut(cut).unwrap();
            let end = view(&l);
            {
                let mut node = net.peers[0].lock().unwrap();
                let bytes = &mut node.online.as_mut().unwrap().selected[0].record.bytes;
                if truncate {
                    bytes.truncate(PAGE)
                } else {
                    bytes[PAGE] ^= 1
                }
            }
            assert_eq!(
                l.read(0, Read::Point(end, 10, Select::Latest)),
                Err(Failure::Corrupt)
            );
        })
    }
}

#[test]
fn takeover_cannot_spend_eight_more_positions_on_a_lagging_peer() {
    struct StopLearning(TestNet);
    impl Network for StopLearning {
        fn send(&self, member: u8, packet: &Packet) -> Option<Response> {
            if packet.is_learning()
                && self.0.peers[member as usize]
                    .lock()
                    .unwrap()
                    .state
                    .head
                    .slot
                    == 8
            {
                return None;
            }
            self.0.send(member, packet)
        }
    }
    fixture(|cfg, net, root| {
        setup(&net);
        let mut leader = Leader::elect(
            cfg,
            1,
            StopLearning(TestNet {
                mask: 3,
                ..net.clone()
            }),
        )
        .unwrap();
        let first = leader
            .prepare_cut(CutMode::InlineSeal, &group(&leader, 10, 1))
            .unwrap();
        leader.publish_cut(first).unwrap();
        flush(&net);
        let txs = group(&leader, 30, 11);
        let second = leader.prepare_cut(CutMode::InlineSeal, &txs).unwrap();
        assert_eq!(leader.publish_cut(second), Err(Failure::Unknown));
        for id in [0, 1] {
            let r = net.peers[id].lock().unwrap();
            let local = r.online.as_ref().unwrap();
            assert_eq!(local.anchor.tip.slot, 8);
            assert_eq!(local.accepted.as_ref().unwrap().record.index.tip.slot, 16);
        }
        drop(leader);
        drop(net);
        let peers = std::array::from_fn(|id| {
            let node = Replica::open(&root.join(id.to_string()), cfg, id as u8).unwrap();
            assert!(node.online.is_none());
            std::sync::Mutex::new(node)
        });
        let reopened = TestNet {
            mask: 5,
            peers: std::sync::Arc::new(peers),
            accept: 7,
            learn: 7,
        };
        assert!(matches!(
            Leader::elect(cfg, 2, reopened.clone()),
            Err(Failure::Limit)
        ));
        let mut recovered = Leader::elect(
            cfg,
            3,
            TestNet {
                mask: 3,
                ..reopened
            },
        )
        .unwrap();
        assert_eq!(recovered.head().slot, 16);
        for chunk in txs.chunks(4) {
            assert_eq!(
                recovered.certify(Mode::Ordered, chunk).unwrap().reused,
                [true; 4]
            );
        }
    })
}

#[test]
fn fork_preserves_permissions_and_does_not_borrow_an_indexed_main_answer() {
    fixture(|cfg, net, _| {
        setup(&net);
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let cut = l
            .prepare_cut(CutMode::InlineSeal, &group(&l, 10, 1))
            .unwrap();
        l.publish_cut(cut).unwrap();
        flush(&net);
        l.commit(&command(&l, Action::Fork { child: 1, owner: 2 }))
            .unwrap();
        flush(&net);
        assert!(net.peers[0].lock().unwrap().online.is_none());
        assert!(l.begin(0, 1, 41).is_err());
        let mut child = l.begin(2, 1, 42).unwrap();
        child.put(10, 12, "child only").unwrap();
        l.certify(Mode::Serial, &[child]).unwrap();
        flush(&net);
        for (actor, branch, expected) in [(0, 0, "input-1"), (2, 1, "child only")] {
            let mut tx = l.begin(actor, branch, 43).unwrap();
            let point = l.point(&mut tx, 10, Select::Latest).unwrap();
            assert_eq!(point.document.unwrap().edit, Edit::Put(expected.into()));
        }
    })
}
