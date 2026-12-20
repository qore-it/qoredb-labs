use super::*;
use branches::Rule;

const BOTH: QuorumLayout = QuorumLayout {
    slices: true,
    joined: true,
};

fn carry(net: &TestNet) {
    for r in net.peers.iter() {
        r.lock().unwrap().use_closure(Closure::Carry).unwrap();
    }
}

fn flush(net: &TestNet) {
    for n in net.peers.iter() {
        n.lock().unwrap().flush_projection().unwrap();
    }
}

fn inputs<N: Network>(l: &Leader<N>) -> Vec<Transaction> {
    (0..8)
        .map(|i| {
            let mut t = l.begin(0, 0, 20 + u64::from(i)).unwrap();
            if i == 0 {
                assert!(
                    l.point(&mut t, 1, Select::Latest)
                        .unwrap()
                        .document
                        .is_none()
                );
            }
            t.put(10 + i, 5, "a:\"slice\" é\n").unwrap();
            t
        })
        .collect()
}

#[test]
fn joined_views_do_not_survive_revocation_erasure_or_new_term() {
    for rule in [Rule::Deny(10, true), Rule::Erase(10)] {
        fixture(|cfg, net, _| {
            carry(&net);
            let mut l = Leader::elect_layout(cfg, 1, net.clone(), BOTH).unwrap();
            let batch = inputs(&l);
            let held = l.prepare_cut(CutMode::InlineSeal, &batch).unwrap();
            l.publish_cut(held).unwrap();
            flush(&net);
            let mut before = l.begin(0, 0, 101).unwrap();
            assert!(
                l.point(&mut before, 10, Select::Latest)
                    .unwrap()
                    .document
                    .is_some()
            );
            let mut cmd = write(view(&l), 82);
            cmd.request.action = Action::Policy(rule);
            l.commit(&cmd).unwrap();
            flush(&net);
            assert!(l.point(&mut before, 10, Select::Latest).is_err());
            let mut fresh = l.begin(0, 0, 102).unwrap();
            assert_eq!(fresh.view().policy, 9);
            assert!(matches!(
                l.point(&mut fresh, 10, Select::Latest),
                Err(Failure::Rejected(
                    branches::Error::Forbidden | branches::Error::Erased
                ))
            ));
            let new = Leader::elect_layout(cfg, 2, net.clone(), BOTH).unwrap();
            assert!(l.begin(0, 0, 103).is_err());
            assert_eq!(new.begin(0, 0, 104).unwrap().view().cut.through, 9);
        })
    }
}

#[test]
fn branch_owner_is_checked_even_at_an_identical_head() {
    fixture(|cfg, net, _| {
        let mut l = Leader::elect_layout(cfg, 1, net.clone(), BOTH).unwrap();
        let mut fork = write(view(&l), 1);
        fork.request.action = Action::Fork { child: 1, owner: 2 };
        l.commit(&fork).unwrap();
        assert!(l.begin(2, 1, 2).is_ok());
        assert!(l.begin(2, 0, 3).is_err());
        assert!(l.begin(0, 1, 4).is_err());
        assert!(l.begin(0, 0, 5).is_ok());
        let isolated = TestNet { mask: 1, ..net };
        assert!(matches!(
            Leader::elect_layout(cfg, 2, isolated, BOTH),
            Err(Failure::NoQuorum)
        ));
    });
}

struct Broken {
    net: TestNet,
    fault: u8,
}
impl Network for Broken {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let mut answer = self.net.send(id, p)?;
        if let Ok(Value::Granted(status, actor, nonce, view)) = &mut answer.value
            && id == 1
        {
            match self.fault {
                0 => *nonce -= 1,
                1 => *actor += 1,
                2 => status.config.generation += 1,
                3 => status.head.slot += 1,
                4 => status.member = 0,
                5 => view.cut.commitment.push('1'),
                6 => view.policy += 1,
                7 => view.branch += 1,
                8 => {
                    status.accepted = Some(Accepted {
                        term: 1,
                        next: status.head.clone(),
                        prefix: None,
                    })
                }
                _ => return None,
            }
        }
        Some(answer)
    }
}

#[test]
fn refuse_stale_or_mismatched_grant_even_if_another_peer_is_clean() {
    fixture(|cfg, net, _| {
        for fault in 0..10 {
            let old = Broken {
                net: TestNet {
                    mask: 3,
                    ..net.clone()
                },
                fault,
            };
            let l = Leader::elect_layout(cfg, 1 + u64::from(fault), old, BOTH).unwrap();
            assert!(matches!(
                l.begin(0, 0, 1),
                Err(Failure::Corrupt | Failure::NoQuorum)
            ));
        }
    });
}

struct ReplyLoss(TestNet);
impl Network for ReplyLoss {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let reply = self.0.send(id, p)?;
        (!p.is_learning()).then_some(reply)
    }
}

#[test]
fn lost_applied_replies_recover_canonical_inputs_and_exact_retry() {
    fixture(|cfg, net, root| {
        carry(&net);
        let mut l = Leader::elect_layout(
            cfg,
            1,
            ReplyLoss(TestNet {
                mask: 3,
                ..net.clone()
            }),
            BOTH,
        )
        .unwrap();
        let original = inputs(&l);
        let cut = l.prepare_cut(CutMode::InlineSeal, &original).unwrap();
        assert_eq!(l.publish_cut(cut), Err(Failure::Unknown));
        assert!(matches!(l.begin(0, 0, 1), Err(Failure::Unknown)));
        let tip = net.peers[0].lock().unwrap().snapshot().unwrap().head;
        for peer in &net.peers[..2] {
            assert_eq!(peer.lock().unwrap().snapshot().unwrap().head.slot, 8);
        }
        drop(l);
        drop(net);
        let peers = std::array::from_fn(|i| {
            Mutex::new(Replica::open(&root.join(i.to_string()), cfg, i as u8).unwrap())
        });
        let reopened = TestNet {
            peers: Arc::new(peers),
            mask: 5,
            accept: 7,
            learn: 7,
        };
        let mut current = Leader::elect_layout(cfg, 2, reopened, BOTH).unwrap();
        assert_eq!(current.head(), &tip);
        let mut read = current.begin(0, 0, 74).unwrap();
        let point = current.point(&mut read, 10, Select::Latest).unwrap();
        assert_eq!(
            point.document.unwrap().edit,
            Edit::Put("a:\"slice\" é\n".into())
        );
        assert!(
            current
                .point(&mut read, 74, Select::Latest)
                .unwrap()
                .document
                .is_none()
        );
        for items in original.chunks(4) {
            let batch = current.certify(Mode::Ordered, items).unwrap();
            assert_eq!(batch.reused, [true; 4]);
        }
        let mut changed = original[0].clone();
        changed.put(98, 2, "different").unwrap();
        assert_eq!(
            current.certify(Mode::Ordered, &[changed]),
            Err(Failure::Rejected(branches::Error::Mismatch))
        );
    });
}

struct StopSecond(TestNet);
impl Network for StopSecond {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        if matches!(&p.call,Call::LearnRun(head,_) if head.slot==16) {
            return None;
        }
        self.0.send(id, p)
    }
}

#[test]
fn a_full_slice_vote_and_one_lagging_window_do_not_share_recovery_credit() {
    fixture(|cfg, net, _| {
        carry(&net);
        let mut l = Leader::elect_layout(
            cfg,
            1,
            StopSecond(TestNet {
                mask: 3,
                ..net.clone()
            }),
            BOTH,
        )
        .unwrap();
        let first = inputs(&l);
        let cut = l.prepare_cut(CutMode::InlineSeal, &first).unwrap();
        l.publish_cut(cut).unwrap();
        flush(&net);
        let second: Vec<_> = (0u8..8)
            .map(|k| {
                let mut next = l.begin(0, 0, 40 + u64::from(k)).unwrap();
                next.put(k + 32, 2, "next").unwrap();
                next
            })
            .collect();
        let cut = l.prepare_cut(CutMode::InlineSeal, &second).unwrap();
        assert_eq!(l.publish_cut(cut), Err(Failure::Unknown));
        assert!(matches!(
            Leader::elect_layout(
                cfg,
                2,
                TestNet {
                    mask: 5,
                    ..net.clone()
                },
                BOTH
            ),
            Err(Failure::Limit)
        ));
        let mut after = Leader::elect_layout(cfg, 3, TestNet { mask: 3, ..net }, BOTH).unwrap();
        assert_eq!(after.head().slot, 16);
        for chunk in second.chunks(4) {
            assert_eq!(
                after.certify(Mode::Ordered, chunk).unwrap().reused,
                [true; 4]
            );
        }
    });
}

#[test]
fn same_slice_verdict_changes_with_the_real_parent() {
    fixture(|cfg, net, _| {
        carry(&net);
        let mut l = Leader::elect_layout(cfg, 1, net.clone(), BOTH).unwrap();
        let original = inputs(&l);
        let cut = l.prepare_cut(CutMode::InlineSeal, &original).unwrap();
        l.commit(&write(view(&l), 1)).unwrap();
        flush(&net);
        let accepted = l.publish_cut(cut).unwrap();
        assert_eq!(accepted.outcomes[0].verdict, Verdict::Conflict);
        flush(&net);
        let mut next = Leader::elect_layout(cfg, 2, net, BOTH).unwrap();
        let again = next.certify(Mode::Ordered, &original[..4]).unwrap();
        assert_eq!(again.outcomes, accepted.outcomes[..4]);
        assert_eq!(again.reused, [true; 4]);
    });
}
