use super::*;

/// Voters 0 and 1 see the same lone vote whether or not lost voter 2 voted.
#[test]
fn a_lone_and_a_hidden_pair_vote_adopt_one_exact_value_after_reboot() {
    for mode in MODES {
        for (accept, label) in [(1u8, "lone vote"), (5, "hidden pair")] {
            let c = Cluster::new(mode);
            let net = c.all(mode);
            let command = {
                let mut first = Leader::elect(
                    c.cfg,
                    1,
                    TestNet {
                        accept,
                        learn: 0,
                        ..net.clone()
                    },
                )
                .unwrap();
                let command = single(&first, 1);
                assert_eq!(first.commit(&command), Err(Failure::Unknown), "{label}");
                command
            };
            for i in 0..3 {
                let r = net.peers[i].lock().unwrap();
                let s = r.snapshot().unwrap();
                assert_eq!(s.head.slot, 0, "{label} voter {i}");
                let voted = (accept & (1 << i)) != 0;
                assert_eq!(s.pending.is_some(), voted, "{label} voter {i}");
                assert_eq!(s.work.votes, u64::from(voted), "{label} voter {i}");
                expect(&r, mode, 0, 0, 0);
            }
            if accept == 5 {
                let a = net.peers[0].lock().unwrap().snapshot().unwrap().pending;
                let b = net.peers[2].lock().unwrap().snapshot().unwrap().pending;
                assert_eq!(a, b, "{label} holds one value");
            }
            drop(net);
            let pair = c.net(mode, 3, 7, 7);
            for i in 0..2 {
                let r = pair.peers[i].lock().unwrap();
                let s = r.snapshot().unwrap();
                assert_eq!(s.head.slot, 0, "{label} reboot voter {i}");
                assert_eq!(
                    s.pending.is_some(),
                    i == 0,
                    "{label} reboot voter {i} keeps only a checked vote"
                );
                assert_eq!(r.closure().unwrap().debt, 0, "{label} reboot voter {i}");
            }
            let mut l = Leader::elect(c.cfg, 2, pair).unwrap();
            assert_eq!(l.head().slot, 1, "{label}");
            assert_eq!(l.commit(&command).unwrap().sequence, 1, "{label}");
            assert_eq!(l.head().slot, 1, "{label} exactly one position");
            assert_eq!(latest(&l, 1, 1).as_deref(), Some("1"), "{label}");
        }
    }
}

/// A vote that only the lost voter holds is no evidence for the survivors, and
/// it can never be served or reclaim the position the pair decides.
#[test]
fn a_vote_held_only_by_the_lost_voter_never_becomes_the_decision() {
    for mode in MODES {
        let c = Cluster::new(mode);
        let net = c.all(mode);
        let old = {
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
            let command = single(&first, 1);
            assert_eq!(first.commit(&command), Err(Failure::Unknown));
            command
        };
        assert!(
            net.peers[0]
                .lock()
                .unwrap()
                .snapshot()
                .unwrap()
                .pending
                .is_some()
        );
        drop(net);
        let pair = c.net(mode, 6, 7, 7);
        for i in 1..3 {
            let r = pair.peers[i].lock().unwrap();
            assert_eq!(r.snapshot().unwrap().head.slot, 0, "survivor {i}");
            assert!(r.snapshot().unwrap().pending.is_none(), "survivor {i}");
            expect(&r, mode, 0, 0, 0);
        }
        let mut l = Leader::elect(c.cfg, 2, pair).unwrap();
        assert_eq!(l.head().slot, 0, "the lost vote authorized nothing");
        let other = single(&l, 2);
        assert_eq!(l.commit(&other).unwrap().sequence, 1);
        assert_eq!(latest(&l, 1, 1).as_deref(), Some("2"));
        if let Ok(receipt) = l.commit(&old) {
            assert!(
                receipt.sequence > 1,
                "the isolated vote cannot claim slot 1"
            );
        }
    }
}

#[test]
fn folding_on_one_survivor_supersedes_the_others_reopened_first_run() {
    struct Partition(TestNet, u8);
    impl Network for Partition {
        fn send(&self, id: u8, p: &Packet) -> Option<Response> {
            match &p.call {
                Call::StageRun(h, _) if h.slot == 4 && self.1 & (1 << id) == 0 => None,
                Call::LearnRun(h, _) if h.slot == 8 => None,
                _ => self.0.send(id, p),
            }
        }
    }
    for mode in [Closure::Carry, Closure::Frontier] {
        for accept in [1, 5] {
            let c = Cluster::new(mode);
            let mut l = Leader::elect(c.cfg, 1, Partition(c.all(mode), accept)).unwrap();
            let first = group(&l, 1);
            let result = l.certify(Mode::Ordered, &first).unwrap();
            let second = group(&l, 2);
            assert_eq!(l.certify(Mode::Ordered, &second), Err(Failure::Unknown));
            drop(l);
            let pair = c.net(mode, 3, 7, 7);
            for (i, head) in [4, 0].into_iter().enumerate() {
                let r = pair.peers[i].lock().unwrap();
                assert_eq!(r.state.head.slot, head);
                assert_eq!(pending(&r), Some(head + 4));
                assert_eq!(r.snapshot().unwrap().work.replayed, head);
            }
            let mut l = Leader::elect(c.cfg, 2, pair.clone()).unwrap();
            assert_eq!(l.head().slot, 8);
            assert_eq!(
                l.certify(Mode::Ordered, &first).unwrap().outcomes,
                result.outcomes
            );
            assert_eq!(l.certify(Mode::Ordered, &second).unwrap().reused, [true; 4]);
            for peer in &pair.peers[..2] {
                let r = peer.lock().unwrap();
                let w = r.snapshot().unwrap().work;
                assert_eq!(w.replayed + w.copied + w.votes, 8);
            }
            assert_eq!(latest(&l, 4, 9).as_deref(), Some("wide 1 3"));
            assert_eq!(latest(&l, 8, 9).as_deref(), Some("wide 2 3"));
        }
    }
}
