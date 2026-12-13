use super::*;
use branches::{Error, Rule};

fn four(l: &Leader<TestNet>) -> Vec<Transaction> {
    (0..4)
        .map(|i| {
            let mut t = l.begin(0, 0, 80 + i).unwrap();
            l.point(&mut t, 8, Select::Latest).unwrap();
            t.put(8 + i as u8, 5, "committed").unwrap();
            t
        })
        .collect()
}

#[test]
fn a_partially_learned_group_is_copied_as_one_closed_prefix() {
    fixture(|cfg, net, _| {
        let mut first = Leader::elect(
            cfg,
            1,
            TestNet {
                learn: 1,
                ..net.clone()
            },
        )
        .unwrap();
        let batch = four(&first);
        assert_eq!(first.certify(Mode::Serial, &batch), Err(Failure::Unknown));
        assert_eq!(net.peers[0].lock().unwrap().state.head.slot, 4);
        assert_eq!(net.peers[1].lock().unwrap().state.head.slot, 0);
        let mut l = Leader::elect(cfg, 2, net.clone()).unwrap();
        assert_eq!(l.head().slot, 4);
        for d in &net.peers[1..] {
            let v = d.lock().unwrap().snapshot().unwrap();
            assert_eq!(v.work.copied, 4);
            assert!(v.pending.is_none());
        }
        let saved = l.certify(Mode::Parallel, &batch).unwrap();
        assert_eq!(saved.reused, [true; 4]);
        assert_eq!(
            saved.outcomes.iter().map(|d| d.verdict).collect::<Vec<_>>(),
            [
                Verdict::Committed,
                Verdict::Conflict,
                Verdict::Conflict,
                Verdict::Conflict
            ]
        );
    });
}

#[test]
fn a_pending_group_consumes_each_of_its_takeover_positions() {
    for n in [4, 5] {
        fixture(|cfg, net, _| {
            let mut l = Leader::elect(
                cfg,
                1,
                TestNet {
                    mask: 3,
                    ..net.clone()
                },
            )
            .unwrap();
            for id in 1..=n {
                l.commit(&write(view(&l), id)).unwrap();
            }
            let mut stalled = Leader::elect(
                cfg,
                2,
                TestNet {
                    mask: 3,
                    learn: 0,
                    ..net.clone()
                },
            )
            .unwrap();
            let pending = four(&stalled);
            assert_eq!(
                stalled.certify(Mode::Ordered, &pending),
                Err(Failure::Unknown)
            );
            let successor = Leader::elect(cfg, 3, TestNet { mask: 6, ..net });
            if n == 4 {
                let mut s = successor.unwrap();
                assert_eq!(s.head().slot, 8);
                assert_eq!(
                    s.certify(Mode::Ordered, &pending).unwrap().reused,
                    [true; 4]
                );
            } else {
                assert!(matches!(successor, Err(Failure::Limit)));
            }
        });
    }
}

#[test]
fn grouped_decisions_recover_from_an_older_applied_cut() {
    fixture(|cfg, net, base| {
        use crate::backup::{self, BackupOptions};
        drop(net);
        let opts = BackupOptions::default();
        let target = base.join("0/view");
        let package = base.join("old");
        backup::backup(&target, &package, opts).unwrap();
        let reopen = || TestNet {
            peers: Arc::new(std::array::from_fn(|i| {
                Mutex::new(Replica::open(&base.join(i.to_string()), cfg, i as u8).unwrap())
            })),
            mask: 7,
            accept: 7,
            learn: 7,
        };
        let mut l = Leader::elect(cfg, 1, reopen()).unwrap();
        let requests = four(&l);
        let original = l.certify(Mode::Parallel, &requests).unwrap();
        drop(l);
        std::fs::remove_dir_all(&target).unwrap();
        backup::restore(&package, &target, opts).unwrap();
        let pair = reopen();
        assert_eq!(
            pair.peers[0]
                .lock()
                .unwrap()
                .snapshot()
                .unwrap()
                .work
                .replayed,
            4
        );
        let mut next = Leader::elect(cfg, 2, pair).unwrap();
        let retried = next.certify(Mode::Serial, &requests).unwrap();
        assert_eq!(retried.outcomes, original.outcomes);
        assert_eq!(retried.reused, [true; 4]);
        assert_eq!(next.head().slot, 4);
    });
}

#[test]
fn client_cannot_forge_a_decision_or_turn_a_failed_read_into_absence() {
    fixture(|cfg, net, _| {
        let mut l = Leader::elect(cfg, 1, net).unwrap();
        let mut bad = l.begin(0, 0, 50).unwrap();
        assert!(l.range(&mut bad, 0, 17, Select::Latest).is_err());
        assert_eq!(l.certify(Mode::Ordered, &[bad]), Err(Failure::Invalid));
        let mut old = l.begin(0, 0, 51).unwrap();
        l.point(&mut old, 2, Select::Latest).unwrap();
        let request = Command {
            actor: 0,
            request: Request {
                id: 1,
                base: view(&l),
                action: Action::Policy(Rule::Deny(2, true)),
            },
        };
        l.commit(&request).unwrap();
        assert_eq!(
            l.point(&mut old, 2, Select::Latest),
            Err(Failure::Rejected(Error::Stale))
        );
        let mut t = l.begin(0, 0, 52).unwrap();
        assert_eq!(
            l.range(&mut t, 1, 4, Select::Latest),
            Err(Failure::Rejected(Error::Forbidden))
        );
        assert!(t.put(9, 1, "x").is_err());
        assert!(l.certify(Mode::Parallel, &[t]).is_err());
        let mut submit = l.begin(0, 0, 53).unwrap();
        submit.put(3, 5, "A").unwrap();
        let input: tx::Input =
            serde_json::from_value(serde_json::to_value(&submit).unwrap()["input"].clone())
                .unwrap();
        let forged = Command {
            actor: 0,
            request: input.request(Verdict::ReadOnly),
        };
        assert_eq!(l.commit(&forged), Err(Failure::Invalid));
        assert_eq!(l.head().slot, 1);
    });
}

#[test]
fn prior_identities_do_not_consume_a_new_position_or_accept_a_different_read_shape() {
    fixture(|cfg, net, _| {
        let mut l = Leader::elect(cfg, 1, net).unwrap();
        let mut range = l.begin(0, 0, 30).unwrap();
        let mut point = range.clone();
        l.range(&mut range, 10, 11, Select::Latest).unwrap();
        l.point(&mut point, 10, Select::Latest).unwrap();
        let one = l.certify(Mode::Ordered, &[range.clone()]).unwrap();
        assert_eq!(one.outcomes[0].verdict, Verdict::ReadOnly);
        assert_eq!(
            l.certify(Mode::Ordered, &[point]),
            Err(Failure::Rejected(Error::Mismatch))
        );
        let mut next = l.begin(0, 0, 31).unwrap();
        next.insert(20, 1, "x").unwrap();
        let plan = l.certify(Mode::Parallel, &[next, range]).unwrap();
        assert_eq!(plan.reused, [false, true]);
        assert_eq!(plan.outcomes[0].receipt.sequence, 2);
        assert_eq!(plan.outcomes[1], one.outcomes[0]);
        assert_eq!(l.head().slot, 2);
    });
}

#[test]
fn branch_visibility_is_part_of_the_probe_and_conflict_key() {
    fixture(|cfg, net, _| {
        let mut l = Leader::elect(cfg, 1, net).unwrap();
        let fork = Command {
            actor: 0,
            request: Request {
                id: 1,
                base: view(&l),
                action: Action::Fork { child: 1, owner: 1 },
            },
        };
        l.commit(&fork).unwrap();
        for (i, mode) in [Mode::Serial, Mode::Ordered, Mode::Parallel]
            .into_iter()
            .enumerate()
        {
            let key = 40 + i as u8;
            let mut a = l.begin(0, 0, 10 + 2 * i as u64).unwrap();
            let mut b = l.begin(1, 1, 11 + 2 * i as u64).unwrap();
            assert!(
                l.range(&mut b, key, key + 1, Select::Latest)
                    .unwrap()
                    .items
                    .is_empty()
            );
            a.insert(key, 5, "parent").unwrap();
            b.insert(key, 5, "sibling").unwrap();
            let result = l.certify(mode, &[a, b]).unwrap();
            assert!(
                result
                    .outcomes
                    .iter()
                    .all(|d| d.verdict == Verdict::Committed)
            );
            assert_eq!(result.work.edges, 0);
        }
    });
}

#[test]
fn authorization_fences_cover_replayed_receipts_too() {
    fixture(|cfg, net, _| {
        let mut l = Leader::elect(cfg, 1, net).unwrap();
        let fork = Command {
            actor: 0,
            request: Request {
                id: 1,
                base: view(&l),
                action: Action::Fork { child: 1, owner: 1 },
            },
        };
        l.commit(&fork).unwrap();
        let mut tx = l.begin(1, 1, 2).unwrap();
        tx.put(17, 0, "only mine").unwrap();
        let saved = l.certify(Mode::Serial, std::slice::from_ref(&tx)).unwrap();
        for blocked in [true, false] {
            let rule = Command {
                actor: 0,
                request: Request {
                    id: if blocked { 3 } else { 4 },
                    base: view(&l),
                    action: Action::Policy(Rule::Block(1, blocked)),
                },
            };
            l.commit(&rule).unwrap();
            let retry = l.certify(Mode::Ordered, std::slice::from_ref(&tx));
            if blocked {
                assert_eq!(retry, Err(Failure::Rejected(Error::Forbidden)));
            } else {
                assert_eq!(retry.unwrap().outcomes, saved.outcomes);
            }
        }
        assert_eq!(l.head().slot, 4);
    });
}

#[test]
fn a_stale_pin_can_only_publish_after_rechecking_all_its_observations() {
    fixture(|cfg, net, _| {
        let mut l = Leader::elect(cfg, 1, net).unwrap();
        let mut dynamic = l.begin(0, 0, 51).unwrap();
        assert!(
            l.range(&mut dynamic, 5, 9, Select::Latest)
                .unwrap()
                .items
                .is_empty()
        );
        let mut other = l.begin(0, 0, 52).unwrap();
        other.insert(8, 4, "phantom").unwrap();
        l.certify(Mode::Ordered, &[other]).unwrap();
        assert!(
            l.point(&mut dynamic, 8, Select::Latest)
                .unwrap()
                .document
                .is_none()
        );
        dynamic.put(42, 1, "stale").unwrap();
        let conflict = l.certify(Mode::Ordered, &[dynamic]).unwrap();
        assert_eq!(conflict.outcomes[0].verdict, Verdict::Conflict);
        let mut later = l.begin(0, 0, 53).unwrap();
        assert!(
            l.point(&mut later, 42, Select::Latest)
                .unwrap()
                .document
                .is_none()
        );
        assert!(
            l.point(&mut later, 8, Select::Latest)
                .unwrap()
                .document
                .is_some()
        );
    });
}
