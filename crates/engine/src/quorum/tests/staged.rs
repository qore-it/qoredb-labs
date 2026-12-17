use super::*;
use std::thread;

fn carry(cfg: Config, net: &TestNet) -> Leader<TestNet> {
    for r in net.peers.iter() {
        r.lock().unwrap().use_closure(Closure::Carry).unwrap();
    }
    Leader::elect(cfg, 1, net.clone()).unwrap()
}

fn put(l: &Leader<impl Network>, id: u64, key: u8) -> Transaction {
    let mut t = l.begin(0, 0, id).unwrap();
    t.put(key, 7, &format!("text {id}")).unwrap();
    t
}

#[test]
fn caller_orders_two_independent_deposits_after_a_competing_commit() {
    fixture(|cfg, net, _| {
        let mut l = carry(cfg, &net);
        let mut left = l.begin(0, 0, 1).unwrap();
        assert!(
            l.range(&mut left, 0, 2, Select::Latest)
                .unwrap()
                .items
                .is_empty()
        );
        left.put(2, 7, "conditional").unwrap();
        let right = put(&l, 2, 3);
        let (a, b) = thread::scope(|s| {
            let job = s.spawn(|| l.stage_intents(std::slice::from_ref(&left)).unwrap());
            let b = l.stage_intents(std::slice::from_ref(&right)).unwrap();
            (job.join().unwrap(), b)
        });
        assert_eq!(l.head().slot, 0);
        assert!(l.read(0, Read::At(0, 1)).is_err());
        l.commit(&write(view(&l), 3)).unwrap();
        let batch = l.order_intents(&[&b, &a]).unwrap();
        assert_eq!(batch.outcomes[0].verdict, Verdict::Committed);
        assert_eq!(batch.outcomes[1].verdict, Verdict::Conflict);
        let again = l.certify(Mode::Serial, &[right, left]).unwrap();
        assert_eq!(again.outcomes, batch.outcomes);
        assert_eq!(again.reused, [true; 2]);
        let Answer::Feed(page) = l.read(0, Read::Feed(view(&l), None, 8)).unwrap() else {
            panic!("missing feed")
        };
        assert_eq!(
            page.items
                .iter()
                .map(|d| (d.position, d.request))
                .collect::<Vec<_>>(),
            [(1, 3), (2, 2)]
        );
        for peer in net.peers.iter() {
            let r = peer.lock().unwrap();
            let c = r.closure().unwrap();
            assert_eq!((c.durable.slot, c.debt, c.work.folds), (1, 2, 1));
            assert_eq!(r.projection().unwrap().debt, 3);
        }
    });
}

#[test]
fn repeated_deposit_and_mixed_retry_cannot_consume_an_extra_position() {
    fixture(|cfg, net, _| {
        let mut l = carry(cfg, &net);
        let tx = put(&l, 1, 2);
        let later = put(&l, 2, 3);
        let old = l.stage_intents(std::slice::from_ref(&tx)).unwrap();
        let repeated = l.stage_intents(std::slice::from_ref(&tx)).unwrap();
        let other = l.stage_intents(&[later]).unwrap();
        assert!(l.order_intents(&[&old, &repeated]).is_err());
        let decided = l.order_intents(&[&repeated]).unwrap();
        let mixed = l.order_intents(&[&old, &other]).unwrap();
        assert_eq!(mixed.reused, [true, false]);
        assert_eq!(mixed.outcomes[0], decided.outcomes[0]);
        assert_eq!(mixed.outcomes[1].receipt.sequence, 2);
        assert_eq!(
            l.order_intents(&[&other, &old]).unwrap().reused,
            [true, true]
        );
        assert_eq!(l.head().slot, 2);
        let mut different = tx;
        different.put(3, 0, "changed").unwrap();
        assert!(l.stage_intents(&[different]).is_err());
        for r in net.peers.iter() {
            let r = r.lock().unwrap();
            assert_eq!(r.intent_io().writes, 2);
            assert_eq!(r.snapshot().unwrap().work.votes, 2);
        }
    });
}

#[test]
fn neither_an_earlier_term_nor_an_earlier_policy_authorizes_a_write() {
    fixture(|cfg, net, _| {
        let mut l = carry(cfg, &net);
        l.certify(Mode::Ordered, &[put(&l, 30, 3)]).unwrap();
        let prior = view(&l);
        let t = put(&l, 1, 3);
        let old = l.stage_intents(std::slice::from_ref(&t)).unwrap();
        let mut next = Leader::elect(cfg, 2, net).unwrap();
        assert_eq!(next.order_intents(&[&old]), Err(Failure::Stale));
        let before = next.stage_intents(std::slice::from_ref(&t)).unwrap();
        let mut erase = write(view(&next), 2);
        erase.request.action = Action::Policy(branches::Rule::Erase(3));
        next.commit(&erase).unwrap();
        assert!(matches!(next.stage_intents(&[t]), Err(Failure::Stale)));
        let batch = next.order_intents(&[&before]).unwrap();
        assert_eq!(batch.outcomes[0].verdict, Verdict::Policy);
        assert_eq!(batch.outcomes[0].receipt.events, 0);
        assert!(next.read(0, Read::Point(prior, 3, Select::Latest)).is_err());
        let Answer::Point(p) = next
            .read(0, Read::Point(view(&next), 3, Select::Latest))
            .unwrap()
        else {
            panic!("expected a redacted document")
        };
        let doc = p.document.unwrap();
        assert_eq!(doc.edit, Edit::Erased);
        assert_eq!(doc.id.transaction, 1);
    });
}

#[test]
fn two_different_majorities_cannot_combine_a_missing_deposit() {
    use std::sync::atomic::{AtomicU8, Ordering};
    struct Split(TestNet, AtomicU8);
    impl Network for &Split {
        fn send(&self, id: u8, packet: &Packet) -> Option<Response> {
            if self.1.load(Ordering::Relaxed) & (1 << id) == 0 {
                return None;
            }
            self.0.send(id, packet)
        }
    }
    fixture(|cfg, net, _| {
        for r in net.peers.iter() {
            r.lock().unwrap().use_closure(Closure::Carry).unwrap();
        }
        let link = Split(net, AtomicU8::new(7));
        let mut l = Leader::elect(cfg, 1, &link).unwrap();
        let x = put(&l, 1, 1);
        let y = put(&l, 2, 2);
        link.1.store(3, Ordering::Relaxed);
        let a = l.stage_intents(&[x]).unwrap();
        link.1.store(6, Ordering::Relaxed);
        let b = l.stage_intents(&[y]).unwrap();
        link.1.store(7, Ordering::Relaxed);
        assert_eq!(l.order_intents(&[&a, &b]), Err(Failure::NoQuorum));
        assert_eq!(l.head().slot, 0);
        l.order_intents(&[&a]).unwrap();
        assert_eq!(l.head().slot, 1);
    });
}

#[test]
fn both_paths_use_one_carried_proof_and_enforce_the_same_tail_budget() {
    for staged in [false, true] {
        fixture(|cfg, net, _| {
            let mut l = carry(cfg, &net);
            let tx: Vec<_> = (1..=9).map(|i| put(&l, i, i as u8)).collect();
            assert!(matches!(l.stage_intents(&tx), Err(Failure::Limit)));
            let a = l.stage_intents(&tx[..8]).unwrap();
            let b = l.stage_intents(&tx[8..]).unwrap();
            assert_eq!(l.order_intents(&[&a, &b]), Err(Failure::Limit));
            let chosen = if staged {
                l.order_intents(&[&a])
            } else {
                l.certify_window(&tx[..8])
            }
            .unwrap();
            assert_eq!(chosen.outcomes.len(), 8);
            assert_eq!(l.order_intents(&[&b]), Err(Failure::Limit));
            assert_eq!(l.certify_window(&tx[8..]), Err(Failure::Limit));
            for p in net.peers.iter() {
                let mut node = p.lock().unwrap();
                assert_eq!(node.closure().unwrap().debt, 8);
                assert_eq!(node.snapshot().unwrap().work.votes, 8);
                node.flush_projection().unwrap();
                assert_eq!(node.closure().unwrap().debt, 0);
            }
            assert_eq!(
                l.order_intents(&[&b]).unwrap().outcomes[0].receipt.sequence,
                9
            );
        });
    }
}

#[test]
fn a_lone_vote_needs_adoption_and_a_lost_learning_response_is_not_an_abort() {
    for allowed in [1, 3, 7] {
        fixture(|cfg, net, _| {
            let mut l = carry(
                cfg,
                &TestNet {
                    accept: allowed,
                    learn: 0,
                    ..net.clone()
                },
            );
            let request = put(&l, 1, 2);
            let p = l.stage_intents(std::slice::from_ref(&request)).unwrap();
            assert_eq!(l.order_intents(&[&p]), Err(Failure::Unknown));
            assert_eq!(l.read(0, Read::At(0, 0)), Err(Failure::Unknown));
            let mut recovered = Leader::elect(cfg, 2, TestNet { mask: 5, ..net }).unwrap();
            assert_eq!(recovered.head().slot, 1);
            let retry = recovered.certify(Mode::Ordered, &[request]).unwrap();
            assert_eq!(retry.reused, [true]);
            assert_eq!(retry.outcomes[0].verdict, Verdict::Committed);
        });
    }
}
