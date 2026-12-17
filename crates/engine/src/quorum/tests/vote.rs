use super::*;
use WindowMode::{Ballot, BallotDraft, DirectDraft};

fn start(net: &TestNet) {
    for p in net.peers.iter() {
        p.lock().unwrap().use_closure(Closure::Carry).unwrap();
    }
}

fn window(l: &Leader<impl Network>) -> Vec<Transaction> {
    (0..8u8)
        .map(|i| {
            let mut t = l.begin(0, 0, u64::from(i) + 1).unwrap();
            match i {
                0 => t.put(11, 2, "first").unwrap(),
                1 => {
                    assert!(
                        l.range(&mut t, 10, 12, Select::Latest)
                            .unwrap()
                            .items
                            .is_empty()
                    );
                    t.put(200, 7, "must not appear").unwrap();
                }
                2 => t.insert(11, 3, "duplicate").unwrap(),
                3 => {
                    assert!(
                        l.point(&mut t, 11, Select::Effective(1))
                            .unwrap()
                            .document
                            .is_none()
                    );
                }
                _ => t.put(i, 10, "committed").unwrap(),
            }
            t
        })
        .collect()
}

#[test]
fn only_one_surviving_acceptance_is_a_recovery_obligation_not_a_readable_suffix() {
    for mode in [Ballot, DirectDraft, BallotDraft] {
        for votes in [1, 5] {
            fixture(|cfg, net, _| {
                start(&net);
                let mut l = Leader::elect(
                    cfg,
                    1,
                    TestNet {
                        accept: votes,
                        learn: 0,
                        ..net.clone()
                    },
                )
                .unwrap();
                let tx = window(&l);
                assert_eq!(l.certify_window_with(mode, &tx), Err(Failure::Unknown));
                assert_eq!(l.read(0, Read::At(0, 0)), Err(Failure::Unknown));
                assert_eq!(l.certify_window_with(mode, &tx), Err(Failure::Unknown));
                let mut voter = net.peers[0].lock().unwrap();
                let snapshot = voter.snapshot().unwrap();
                assert_eq!(snapshot.head.slot, 0);
                assert_eq!(snapshot.pending.unwrap().slot, 8);
                assert_eq!(voter.projection().unwrap().debt, 0);
                let cost = voter.last_vote().unwrap();
                assert_eq!(cost.draft.is_some(), mode != Ballot);
                assert!(cost.validation.1 <= cost.prepared && cost.prepared <= cost.ledger.0);
                let denied = voter.handle(Packet {
                    config: cfg,
                    term: 1,
                    member: 0,
                    call: Call::Read(snapshot.head.clone(), 0, Read::At(0, 0)),
                });
                assert!(denied.fenced());
                let other = voter.handle(Packet {
                    config: cfg,
                    term: 1,
                    member: 0,
                    call: Call::Ballot(snapshot.head, vec![tx[4].input.clone()], true),
                });
                assert!(other.fenced());
                assert!(voter.last_vote().is_none());
                assert_eq!(voter.snapshot().unwrap().work.votes, 8);
                drop(voter);
                let mut second = Leader::elect(cfg, 2, TestNet { mask: 3, ..net }).unwrap();
                assert_eq!(second.head().slot, 8);
                let retry = second.certify(Mode::Ordered, &tx[..4]).unwrap();
                assert_eq!(retry.reused, [true; 4]);
                assert_eq!(
                    retry.outcomes.iter().map(|v| v.verdict).collect::<Vec<_>>(),
                    [
                        Verdict::Committed,
                        Verdict::Conflict,
                        Verdict::Exists,
                        Verdict::ReadOnly
                    ]
                );
                let Answer::Feed(page) =
                    second.read(0, Read::Feed(view(&second), None, 8)).unwrap()
                else {
                    panic!()
                };
                assert_eq!(
                    page.items.iter().map(|d| d.position).collect::<Vec<_>>(),
                    [1, 5, 6, 7, 8]
                );
            });
        }
    }
}

struct LoseAfterApply(TestNet);
impl Network for LoseAfterApply {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let answer = self.0.send(id, p)?;
        (!p.is_learning()).then_some(answer)
    }
}

#[test]
fn lost_replies_after_majority_application_do_not_allow_a_second_decision() {
    for mode in [WindowMode::Direct, Ballot, DirectDraft, BallotDraft] {
        fixture(|cfg, net, _| {
            start(&net);
            let split = TestNet {
                learn: 3,
                ..net.clone()
            };
            let mut first = Leader::elect(cfg, 1, LoseAfterApply(split)).unwrap();
            let tx = window(&first);
            assert_eq!(first.certify_window_with(mode, &tx), Err(Failure::Unknown));
            assert_eq!(first.head().slot, 0);
            assert_eq!(first.read(0, Read::View(0, None)), Err(Failure::Unknown));
            let learned = net.peers[1].lock().unwrap().snapshot().unwrap().head;
            assert_eq!(learned.slot, 8);
            assert_eq!(
                net.peers[2].lock().unwrap().snapshot().unwrap().pending,
                Some(learned.clone())
            );
            let mut second = Leader::elect(
                cfg,
                2,
                TestNet {
                    mask: 6,
                    ..net.clone()
                },
            )
            .unwrap();
            assert_eq!(second.head(), &learned);
            for part in tx.chunks(4) {
                assert_eq!(
                    second.certify(Mode::Ordered, part).unwrap().reused,
                    [true; 4]
                );
            }
            let caught = net.peers[2].lock().unwrap().snapshot().unwrap();
            assert_eq!(caught.head, learned);
            assert_eq!(caught.pending, None);
            assert_eq!(caught.work.copied, 8);
            assert_eq!(caught.work.votes, 8);
        });
    }
}

#[test]
fn a_ballot_checks_the_exact_parent_and_cannot_hide_a_ninth_position() {
    fixture(|cfg, net, _| {
        start(&net);
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let tx = window(&l);
        let mut ninth = l.begin(0, 0, 9).unwrap();
        ninth.put(90, 1, "later").unwrap();
        l.certify_window_with(BallotDraft, &tx).unwrap();
        let mut wrong = l.head().clone();
        wrong.digest = Head::initial(cfg.domain).digest;
        for (id, p) in net.peers.iter().enumerate() {
            let mut voter = p.lock().unwrap();
            let probe = |parent| Packet {
                config: cfg,
                term: 1,
                member: id as u8,
                call: Call::Ballot(parent, vec![ninth.input.clone()], true),
            };
            assert!(voter.handle(probe(wrong.clone())).fenced());
            assert!(matches!(
                voter.handle(probe(l.head().clone())).value,
                Err(Failure::Limit)
            ));
            assert_eq!(voter.closure().unwrap().debt, 8);
            assert!(voter.snapshot().unwrap().pending.is_none());
            voter.flush_projection().unwrap();
            assert!(voter.handle(probe(wrong.clone())).fenced());
            assert_eq!(voter.snapshot().unwrap().work.votes, 8);
        }
        let next = l.certify_window_with(Ballot, &[ninth]).unwrap();
        assert_eq!(next.outcomes[0].receipt.sequence, 9);
        assert_eq!(next.outcomes[0].verdict, Verdict::Committed);
    });
}

struct Alter(TestNet, bool);
impl Network for Alter {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let mut response = self.0.send(id, p)?;
        if let Ok(Value::Certified(_, plan)) = &mut response.value
            && (self.1 || id == 1)
        {
            plan.outcomes[1].verdict = Verdict::Exists;
        }
        Some(response)
    }
}

#[test]
fn even_unanimous_wrong_receipts_cannot_advance_the_proposer() {
    for unanimous in [true, false] {
        fixture(|cfg, net, _| {
            start(&net);
            let mut l = Leader::elect(cfg, 1, Alter(net.clone(), unanimous)).unwrap();
            let tx = window(&l);
            assert_eq!(
                l.certify_window_with(BallotDraft, &tx),
                Err(Failure::Unknown)
            );
            assert_eq!(l.head().slot, 0);
            for p in net.peers.iter() {
                let s = p.lock().unwrap().snapshot().unwrap();
                assert_eq!(s.work.learned, 0);
                assert!(s.pending.is_some());
            }
            let mut again = Leader::elect(cfg, 2, net).unwrap();
            assert_eq!(
                again.certify(Mode::Ordered, &tx[..4]).unwrap().outcomes[1].verdict,
                Verdict::Conflict
            );
        });
    }
}

#[test]
fn no_vote_for_invalid_duplicate_or_oversized_inputs() {
    fixture(|cfg, net, _| {
        start(&net);
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut tx = window(&l);
        tx.push(tx[0].clone());
        assert_eq!(l.certify_window_with(Ballot, &tx), Err(Failure::Limit));
        assert_eq!(
            l.certify_window_with(BallotDraft, &[tx[0].clone(), tx[0].clone()]),
            Err(Failure::Invalid)
        );
        assert!(tx[0].put(11, 5, "bad").is_err());
        assert_eq!(
            l.certify_window_with(Ballot, &tx[..1]),
            Err(Failure::Invalid)
        );
        assert!(
            net.peers
                .iter()
                .all(|p| p.lock().unwrap().snapshot().unwrap().work.votes == 0)
        );
        assert_eq!(
            l.certify_window_with(BallotDraft, &tx[4..8])
                .unwrap()
                .outcomes
                .len(),
            4
        );
    });
}

#[test]
fn a_newer_term_fences_all_old_ballots_and_historical_reads() {
    fixture(|cfg, net, _| {
        start(&net);
        let mut old = Leader::elect(cfg, 1, net.clone()).unwrap();
        let t = window(&old);
        let mut good = Leader::elect(cfg, 2, net.clone()).unwrap();
        assert_eq!(
            old.certify_window_with(BallotDraft, &t),
            Err(Failure::Unknown)
        );
        assert_eq!(old.read(0, Read::View(0, None)), Err(Failure::Unknown));
        let base = view(&good);
        let mut revoke = write(base.clone(), 900);
        revoke.request.action = Action::Policy(branches::Rule::Erase(11));
        good.commit(&revoke).unwrap();
        for p in net.peers.iter() {
            p.lock().unwrap().flush_projection().unwrap();
        }
        let decided = good.certify_window_with(BallotDraft, &t).unwrap();
        assert!(
            decided
                .outcomes
                .iter()
                .all(|d| d.verdict == Verdict::Policy && d.receipt.events == 0)
        );
        assert!(good.read(0, Read::Point(base, 11, Select::Latest)).is_err());
        let Answer::Feed(feed) = good.read(0, Read::Feed(view(&good), None, 16)).unwrap() else {
            panic!()
        };
        assert!(feed.items.is_empty());
    });
}

#[test]
fn mixed_branch_votes_keep_private_ranking_and_the_older_cut() {
    for mode in [WindowMode::Direct, Ballot, DirectDraft, BallotDraft] {
        fixture(|cfg, net, _| {
            start(&net);
            let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
            let mut fork = write(view(&l), 100);
            fork.request.action = Action::Fork { child: 1, owner: 1 };
            l.commit(&fork).unwrap();
            for p in net.peers.iter() {
                p.lock().unwrap().flush_projection().unwrap();
            }
            let mut root = l.begin(0, 0, 101).unwrap();
            let mut child = l.begin(1, 1, 102).unwrap();
            let old = child.view().clone();
            root.insert(4, 5, "red parent").unwrap();
            child.insert(4, 5, "blue private").unwrap();
            let inputs = [root, child];
            let decisions = l.certify_window_with(mode, &inputs).unwrap();
            assert!(
                decisions
                    .outcomes
                    .iter()
                    .all(|d| d.verdict == Verdict::Committed)
            );
            let search = |s: &Leader<TestNet>, actor: u32, v: View| {
                let q = Query {
                    select: Select::Latest,
                    start: 0,
                    end: 20,
                    text: Some("blue".into()),
                };
                let Answer::Hits(results) = s.read(actor, Read::Page(v, q, None, 4)).unwrap()
                else {
                    panic!()
                };
                results.items
            };
            let check = |s: &Leader<TestNet>| {
                let Answer::View(latest) = s.read(1, Read::View(1, None)).unwrap() else {
                    panic!()
                };
                assert!(
                    s.read(0, Read::Point(latest.clone(), 4, Select::Latest))
                        .is_err()
                );
                assert!(search(s, 0, view(s)).is_empty());
                assert!(search(s, 1, old.clone()).is_empty());
                let hits = search(s, 1, latest);
                assert_eq!(hits.len(), 1);
                assert_eq!(hits[0].doc.id.transaction, 3);
                assert_eq!(hits[0].doc.edit.text(), Some("blue private"));
                assert!(hits[0].score.is_some());
            };
            check(&l);
            let mut again = Leader::elect(cfg, 2, net).unwrap();
            check(&again);
            let retry = again.certify(Mode::Ordered, &inputs).unwrap();
            assert_eq!(retry.reused, [true; 2]);
            assert_eq!(retry.outcomes, decisions.outcomes);
        });
    }
}
