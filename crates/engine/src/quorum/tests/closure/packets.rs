use super::*;

/// An unchosen local vote is not client authority: it serves no read, cannot be
/// learned from a packet, and a minority can neither elect nor decide.
#[test]
fn an_unresolved_vote_is_never_served_even_at_the_learned_head() {
    for mode in MODES {
        let c = Cluster::new(mode);
        let net = c.all(mode);
        let mut l = Leader::elect(
            c.cfg,
            1,
            TestNet {
                accept: 1,
                learn: 0,
                ..net.clone()
            },
        )
        .unwrap();
        let command = single(&l, 7);
        assert_eq!(l.commit(&command), Err(Failure::Unknown));
        let head = {
            let r = net.peers[0].lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!(s.head.slot, 0);
            assert_eq!(r.closure().unwrap().debt, 0, "a vote is not learned");
            s.pending.clone().unwrap()
        };
        let bogus = Head {
            slot: 9,
            digest: "bogus".into(),
            policy: 0,
        };
        for target in [head, Head::initial(c.cfg.domain), bogus] {
            let packet = Packet {
                config: c.cfg,
                member: 0,
                term: 1,
                call: Call::Read(target, 0, Read::View(0, None)),
            };
            assert!(
                matches!(ask(&net, 0, packet), Err(Failure::Stale)),
                "an outstanding vote refuses every read"
            );
        }
        let next = Head {
            slot: 1,
            digest: "other".into(),
            policy: 0,
        };
        let packet = Packet {
            config: c.cfg,
            member: 0,
            term: 1,
            call: Call::Learn(next, [0, 1]),
        };
        assert!(matches!(ask(&net, 0, packet), Err(Failure::Stale)));
        {
            let r = net.peers[0].lock().unwrap();
            assert_eq!(r.snapshot().unwrap().work.votes, 1);
            assert!(r.snapshot().unwrap().pending.is_some());
        }
        assert!(matches!(
            Leader::elect(
                c.cfg,
                2,
                TestNet {
                    mask: 4,
                    ..net.clone()
                }
            ),
            Err(Failure::NoQuorum)
        ));
        let mut l = Leader::elect(
            c.cfg,
            2,
            TestNet {
                mask: 3,
                ..net.clone()
            },
        )
        .unwrap();
        assert_eq!(l.head().slot, 1);
        assert_eq!(l.commit(&command).unwrap().sequence, 1);
        assert_eq!(latest(&l, 1, 1).as_deref(), Some("7"));
    }
}

/// Delayed and mismatched packets are fenced without consuming a vote or
/// changing any decision.
#[test]
fn delayed_and_mismatched_packets_are_fenced_without_consuming_a_vote() {
    for mode in MODES {
        let c = Cluster::new(mode);
        let net = c.all(mode);
        let first = Leader::elect(c.cfg, 1, net.clone()).unwrap();
        let base = view(&first);
        let head = first.head().clone();
        let command = write(base.clone(), 11);
        drop(first);
        let old = Packet {
            config: c.cfg,
            member: 0,
            term: 1,
            call: Call::Accept(head.clone(), command.clone()),
        };
        let cases = [
            Packet {
                config: c.cfg,
                member: 1,
                term: 1,
                call: Call::Read(head.clone(), 0, Read::View(0, None)),
            },
            Packet {
                config: Config {
                    generation: 2,
                    ..c.cfg
                },
                member: 0,
                term: 1,
                call: Call::Read(head.clone(), 0, Read::View(0, None)),
            },
            Packet {
                config: c.cfg,
                member: 0,
                term: 0,
                call: Call::Read(head.clone(), 0, Read::View(0, None)),
            },
        ];
        for packet in cases {
            assert!(matches!(ask(&net, 0, packet), Err(Failure::Stale)));
        }
        let mut second = Leader::elect(
            c.cfg,
            2,
            TestNet {
                mask: 3,
                ..net.clone()
            },
        )
        .unwrap();
        assert!(matches!(ask(&net, 0, old), Err(Failure::Stale)));
        let late = Packet {
            config: c.cfg,
            member: 0,
            term: 1,
            call: Call::Learn(head.clone(), [0, 1]),
        };
        assert!(matches!(ask(&net, 0, late), Err(Failure::Stale)));
        {
            let r = net.peers[0].lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!(s.head, head, "the fenced packet changed nothing");
            assert_eq!(s.term, 2);
            assert_eq!(s.work.votes, 0, "no vote was consumed");
            assert!(s.pending.is_none());
        }
        assert_eq!(second.commit(&command).unwrap().sequence, 1);
        assert_eq!(second.head().slot, 1);
        assert_eq!(latest(&second, 1, 1).as_deref(), Some("11"));
        let tampered = Packet {
            config: c.cfg,
            member: 0,
            term: 2,
            call: Call::Accept(
                Head {
                    slot: 0,
                    digest: "other".into(),
                    policy: 0,
                },
                write(base.clone(), 12),
            ),
        };
        assert!(matches!(ask(&net, 0, tampered), Err(Failure::Stale)));
    }
}
