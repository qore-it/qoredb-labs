use super::*;
use CutMode::{Inline, InlineSeal, Reference, ReferenceSeal};

const MODES: [CutMode; 4] = [Inline, InlineSeal, Reference, ReferenceSeal];

fn carry(net: &TestNet) {
    for n in net.peers.iter() {
        n.lock().unwrap().use_closure(Closure::Carry).unwrap();
    }
}
fn flush(net: &TestNet) {
    for n in net.peers.iter() {
        n.lock().unwrap().flush_projection().unwrap();
    }
}

#[test]
fn each_cut_switches_private_search_feed_and_retries_together() {
    for mode in MODES {
        fixture(|cfg, net, root| {
            carry(&net);
            let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
            let mut fork = write(view(&l), 1);
            fork.request.action = Action::Fork { child: 1, owner: 2 };
            l.commit(&fork).unwrap();
            flush(&net);
            let mut parent = l.begin(0, 0, 100).unwrap();
            l.range(&mut parent, 0, 4, Select::Latest).unwrap();
            parent.put(8, 3, "must not appear").unwrap();
            let mut child = l.begin(2, 1, 101).unwrap();
            let old = child.view().clone();
            l.range(&mut child, 0, 4, Select::Latest).unwrap();
            child.insert(1, 3, "private island").unwrap();
            let mut unique = l.begin(2, 1, 102).unwrap();
            unique.insert(1, 5, "second").unwrap();
            let mut historical = l.begin(0, 0, 103).unwrap();
            l.point(&mut historical, 1, Select::Effective(4)).unwrap();
            let group = [parent, child, unique, historical];
            let held = l.prepare_cut(mode, &group).unwrap();
            assert_eq!(l.head().slot, 1);
            l.commit(&write(view(&l), 2)).unwrap();
            flush(&net);
            let actual = l.publish_cut(held).unwrap();
            assert_eq!(
                actual
                    .outcomes
                    .iter()
                    .map(|d| d.verdict)
                    .collect::<Vec<_>>(),
                [
                    Verdict::Conflict,
                    Verdict::Committed,
                    Verdict::Exists,
                    Verdict::ReadOnly
                ]
            );
            for n in net.peers.iter() {
                let n = n.lock().unwrap();
                let cost = n.cut_work();
                assert_eq!(cost.resolved, if mode.sealed() { 0 } else { 4 });
                assert_eq!(
                    cost.checked_frames,
                    if mode.sealed() {
                        1 + u64::from(mode.deposited())
                    } else {
                        0
                    }
                );
                assert_eq!(cost.checked_bytes != 0, mode.sealed());
                assert_eq!(n.intent_io().reads, if mode == Reference { 4 } else { 0 });
                assert_eq!(n.projection().unwrap().debt, 4);
            }
            let verify = |s: &Leader<TestNet>| {
                let Answer::View(current) = s.read(2, Read::View(1, None)).unwrap() else {
                    panic!()
                };
                assert_eq!(current.cut.through, 6);
                assert!(
                    s.read(0, Read::Point(current.clone(), 1, Select::Latest))
                        .is_err()
                );
                for (actor, pin, expected) in [
                    (2, current.clone(), 1),
                    (2, old.clone(), 0),
                    (0, view(s), 0),
                ] {
                    let q = Query {
                        select: Select::Latest,
                        start: 0,
                        end: 16,
                        text: Some("island".into()),
                    };
                    let Answer::Hits(page) = s.read(actor, Read::Page(pin, q, None, 8)).unwrap()
                    else {
                        panic!()
                    };
                    assert_eq!(page.items.len(), expected);
                    if expected == 1 {
                        assert_eq!(page.items[0].doc.id.transaction, 4);
                        assert!(page.items[0].score.is_some());
                    }
                }
                let Answer::Feed(feed) = s.read(2, Read::Feed(current, None, 10)).unwrap() else {
                    panic!()
                };
                assert_eq!(
                    feed.items.iter().map(|v| v.position).collect::<Vec<_>>(),
                    [4]
                );
            };
            verify(&l);
            let tip = l.head().clone();
            flush(&net);
            drop(l);
            drop(net);
            let peers = Arc::new(std::array::from_fn(|i| {
                Mutex::new(Replica::open(&root.join(i.to_string()), cfg, i as u8).unwrap())
            }));
            let mut new = Leader::elect(
                cfg,
                2,
                TestNet {
                    peers,
                    mask: 5,
                    accept: 7,
                    learn: 7,
                },
            )
            .unwrap();
            verify(&new);
            let retry = new.certify(Mode::Ordered, &group).unwrap();
            assert_eq!(retry.reused, [true; 4]);
            assert_eq!(retry.outcomes, actual.outcomes);
            assert_eq!(*new.head(), tip);
        });
    }
}

#[test]
fn a_partial_acceptance_is_recovered_even_on_an_unprepared_peer() {
    for mode in MODES {
        fixture(|cfg, net, _| {
            carry(&net);
            let mut l = Leader::elect(
                cfg,
                1,
                TestNet {
                    mask: 3,
                    accept: 1,
                    ..net.clone()
                },
            )
            .unwrap();
            let txs: Vec<_> = (1..=8)
                .map(|id| {
                    let mut t = l.begin(0, 0, id).unwrap();
                    t.insert(id as u8, 7, "fresh").unwrap();
                    t
                })
                .collect();
            let cut = l.prepare_cut(mode, &txs).unwrap();
            assert_eq!(l.publish_cut(cut), Err(Failure::Unknown));
            assert_eq!(l.read(0, Read::View(0, None)), Err(Failure::Unknown));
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
            assert_eq!(net.peers[2].lock().unwrap().intent_io().writes, 0);
            for batch in txs.chunks(4) {
                let result = recovered.certify(Mode::Ordered, batch).unwrap();
                assert_eq!(result.reused, [true; 4]);
                assert!(
                    result
                        .outcomes
                        .iter()
                        .all(|d| d.verdict == Verdict::Committed)
                );
            }
            let mut last = recovered.begin(0, 0, 9).unwrap();
            last.put(12, 7, "after").unwrap();
            assert!(matches!(
                recovered.prepare_cut(mode, &[last]),
                Err(Failure::Limit)
            ));
        });
    }
}

#[test]
fn eviction_term_policy_and_request_reuse_do_not_grant_an_old_handle_authority() {
    for mode in [InlineSeal, ReferenceSeal] {
        for loss in 0..4 {
            fixture(|cfg, net, _| {
                carry(&net);
                let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
                let mut original = l.begin(0, 0, 10).unwrap();
                original.put(7, 1, "private").unwrap();
                let held = l.prepare_cut(mode, &[original]).unwrap();
                let expected = match loss {
                    0 => {
                        let other = l.begin(0, 0, 11).unwrap();
                        l.prepare_cut(mode, &[other]).unwrap();
                        Failure::Unknown
                    }
                    1 => {
                        l = Leader::elect(cfg, 2, net.clone()).unwrap();
                        Failure::Stale
                    }
                    2 => {
                        let mut deny = write(view(&l), 12);
                        deny.request.action = Action::Policy(branches::Rule::Erase(7));
                        l.commit(&deny).unwrap();
                        flush(&net);
                        Failure::Stale
                    }
                    _ => {
                        l.commit(&write(view(&l), 10)).unwrap();
                        flush(&net);
                        Failure::Unknown
                    }
                };
                assert_eq!(l.publish_cut(held), Err(expected));
                let current = Leader::elect(cfg, 3, net).unwrap();
                assert_eq!(current.head().slot, u64::from(loss >= 2));
            });
        }
    }
}
