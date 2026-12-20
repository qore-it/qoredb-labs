use super::oracle::Oracle;
use super::support::*;
use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

struct DropMember(TestNet, u8);

impl Network for DropMember {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        if id == self.1 {
            None
        } else {
            self.0.send(id, p)
        }
    }
}

struct DropLearnReply(TestNet);

impl Network for DropLearnReply {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let response = self.0.send(id, p)?;
        (!p.is_learning()).then_some(response)
    }
}

#[derive(Clone)]
struct Switch {
    net: TestNet,
    accept: Arc<AtomicU8>,
    learn: Arc<AtomicU8>,
}

impl Switch {
    fn new(net: TestNet) -> Self {
        Self {
            net,
            accept: Arc::new(AtomicU8::new(7)),
            learn: Arc::new(AtomicU8::new(7)),
        }
    }

    fn set(&self, accept: u8, learn: u8) {
        self.accept.store(accept, Ordering::SeqCst);
        self.learn.store(learn, Ordering::SeqCst);
    }
}

impl Network for Switch {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        TestNet {
            peers: self.net.peers.clone(),
            mask: self.net.mask,
            accept: self.accept.load(Ordering::SeqCst),
            learn: self.learn.load(Ordering::SeqCst),
        }
        .send(id, p)
    }
}

#[test]
fn rotating_pairs_both_directions_repair_lagging_and_retry_exactly() {
    for reverse in [false, true] {
        let d = Domain::new();
        let masks = if reverse {
            [3u8, 5, 6, 3]
        } else {
            [3, 6, 5, 3]
        };
        let joiners = if reverse {
            [0u8, 2, 1, 0]
        } else {
            [0, 2, 0, 1]
        };
        let mut txs_all = Vec::new();
        let mut outcomes_all = Vec::new();
        let mut expected = 8u64;

        let net = d.reopen(masks[0], 7, 7);
        let mut leader = Leader::elect(d.cfg, 1, net.clone()).unwrap();
        let txs = window(&leader, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
        let first = publish_checked(&mut leader, &txs, 1);
        assert_eq!(leader.head().slot, 8);
        flush(&net);
        assert_eq!(
            net.peers[2].lock().unwrap().snapshot().unwrap().head.slot,
            0
        );
        drop(leader);
        drop(net);
        outcomes_all.push(first.outcomes);
        txs_all.push(txs);

        for (leg, &mask) in masks.iter().enumerate().skip(1) {
            let net = d.reopen(mask, 7, 7);
            let joiner = joiners[leg];
            assert_eq!(
                net.peers[joiner as usize]
                    .lock()
                    .unwrap()
                    .snapshot()
                    .unwrap()
                    .head
                    .slot,
                expected - 8,
                "the joiner is one window behind"
            );
            let mut leader = Leader::elect(d.cfg, leg as u64 + 1, net.clone()).unwrap();
            assert_eq!(leader.head().slot, expected, "pair {mask} catches up");
            for &m in &[0u8, 1, 2] {
                if mask & (1 << m) != 0 {
                    let r = net.peers[m as usize].lock().unwrap();
                    let s = r.snapshot().unwrap();
                    assert_eq!(s.head.slot, expected, "pair member {m} at leg {leg}");
                    assert!(s.pending.is_none(), "no pending vote at member {m}");
                }
            }
            if leg <= 2 {
                flush(&net);
                let base = 10 + (leg as u8) * 20;
                let tag = leg;
                let ids: [u64; 8] = std::array::from_fn(|i| 100 * (leg as u64 + 1) + i as u64);
                let txs = window(&leader, ids, base, tag);
                let batch = publish_checked(&mut leader, &txs, expected + 1);
                expected += 8;
                assert_eq!(leader.head().slot, expected);
                flush(&net);
                drop(leader);
                drop(net);
                outcomes_all.push(batch.outcomes);
                txs_all.push(txs);
            } else {
                let before = native_snapshot(&net);
                for (txs, want) in txs_all.iter().zip(&outcomes_all) {
                    for (chunk, expected_chunk) in txs.chunks(4).zip(want.chunks(4)) {
                        let got = leader.certify(Mode::Ordered, chunk).unwrap();
                        assert_eq!(got.reused, vec![true; chunk.len()]);
                        assert_eq!(got.outcomes.as_slice(), expected_chunk);
                    }
                }
                assert_eq!(leader.head().slot, 24, "retry takes no new position");
                assert_eq!(native_snapshot(&net), before);
                drop(leader);
                drop(net);
            }
        }
        let all = d.reopen(3, 7, 7);
        let leader = Leader::elect(d.cfg, 5, all.clone()).unwrap();
        assert_eq!(leader.head().slot, 24);
        for i in 0..3 {
            assert_eq!(
                all.peers[i].lock().unwrap().snapshot().unwrap().head.slot,
                24,
                "all members agree after rotation"
            );
        }
    }
}
fn native_snapshot(net: &TestNet) -> [u64; 3] {
    std::array::from_fn(|i| {
        let r = net.peers[i].lock().unwrap();
        let s = r.snapshot().unwrap();
        s.head.slot + s.work.votes
    })
}

#[test]
fn fence_refuses_lag_past_eight_and_lone_ballot_union() {
    {
        let d = Domain::new();
        let net = d.reopen(3, 7, 7);
        let mut leader = Leader::elect(d.cfg, 1, net.clone()).unwrap();
        let first = window(&leader, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
        publish_checked(&mut leader, &first, 1);
        flush(&net);
        let second = window(&leader, [200, 201, 202, 203, 204, 205, 206, 207], 30, 1);
        publish_checked(&mut leader, &second, 9);
        assert_eq!(leader.head().slot, 16);
        flush(&net);
        drop(leader);
        let lagging = TestNet {
            mask: 6,
            ..net.clone()
        };
        assert!(matches!(
            Leader::elect(d.cfg, 2, lagging),
            Err(Failure::Limit)
        ));
        assert_eq!(
            net.peers[2].lock().unwrap().snapshot().unwrap().head.slot,
            0
        );
    }
    {
        let d = Domain::new();
        let base = d.reopen(3, 7, 7);
        let wire = Switch::new(base.clone());
        let control = wire.clone();
        let mut leader = Leader::elect(d.cfg, 1, wire).unwrap();
        let txs = window(&leader, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
        publish_checked(&mut leader, &txs, 1);
        flush(&base);
        control.set(2, 0);
        assert_eq!(
            leader.commit(&write_command(view_of(&leader), 77)),
            Err(Failure::Unknown)
        );
        {
            let r = base.peers[1].lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!(s.head.slot, 8);
            assert_eq!(s.pending.as_ref().map(|h| h.slot), Some(9));
        }
        drop(leader);
        let pair = TestNet {
            mask: 6,
            ..base.clone()
        };
        assert!(
            matches!(Leader::elect(d.cfg, 2, pair), Err(Failure::Limit)),
            "lone width one plus eight-position lag is over the bound"
        );
    }
}

#[test]
fn lost_overlapping_voter_is_replaced_by_real_pair_votes_over_lone_old_ballot() {
    let d = Domain::new();
    let base = d.reopen(3, 7, 7);
    let wire = Switch::new(base.clone());
    let control = wire.clone();
    let mut leader = Leader::elect(d.cfg, 1, wire).unwrap();
    let txs = window(&leader, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
    publish_checked(&mut leader, &txs, 1);
    flush(&base);
    control.set(2, 0);
    assert_eq!(
        leader.commit(&write_command(view_of(&leader), 77)),
        Err(Failure::Unknown)
    );
    assert_eq!(
        base.peers[1]
            .lock()
            .unwrap()
            .snapshot()
            .unwrap()
            .pending
            .as_ref()
            .map(|h| h.slot),
        Some(9)
    );
    drop(leader);
    drop(control);
    drop(base);

    let reopened = d.reopen(7, 7, 7);
    let wire = DropMember(reopened.clone(), 1);
    let mut current = Leader::elect(d.cfg, 2, wire).unwrap();
    assert_eq!(current.head().slot, 8);
    assert_eq!(
        reopened.peers[1]
            .lock()
            .unwrap()
            .snapshot()
            .unwrap()
            .head
            .slot,
        8
    );
    assert_eq!(
        reopened.peers[2]
            .lock()
            .unwrap()
            .snapshot()
            .unwrap()
            .head
            .slot,
        8
    );
    let receipt = current
        .commit(&write_command(view_of(&current), 501))
        .unwrap();
    assert_eq!(receipt.sequence, 9);
    let view = view_of(&current);
    let Answer::Point(p) = current
        .read(0, Read::Point(view, 1, Select::Latest))
        .unwrap()
    else {
        panic!("point")
    };
    assert_eq!(p.document.unwrap().edit, Edit::Put("501".into()));
    assert_eq!(
        reopened.peers[0]
            .lock()
            .unwrap()
            .snapshot()
            .unwrap()
            .head
            .slot,
        9
    );
    assert_eq!(
        reopened.peers[2]
            .lock()
            .unwrap()
            .snapshot()
            .unwrap()
            .head
            .slot,
        9
    );
    drop(current);
    drop(reopened);

    let all = d.reopen(7, 7, 7);
    let repaired = Leader::elect(d.cfg, 3, all.clone()).unwrap();
    assert_eq!(repaired.head().slot, 9);
    for i in 0..3 {
        let r = all.peers[i].lock().unwrap();
        let s = r.snapshot().unwrap();
        assert_eq!(s.head.slot, 9, "member {i}");
        assert!(s.pending.is_none(), "old lone ballot is superseded at {i}");
    }
    let view = view_of(&repaired);
    let Answer::Point(p) = repaired
        .read(0, Read::Point(view, 1, Select::Latest))
        .unwrap()
    else {
        panic!("point")
    };
    assert_eq!(p.document.unwrap().edit, Edit::Put("501".into()));
}

fn ambiguous_publish<N: Network>(mut leader: Leader<N>) -> Vec<Transaction> {
    let txs = window(&leader, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
    let cut = leader.prepare_cut(CutMode::InlineSeal, &txs).unwrap();
    assert_eq!(
        leader.publish_cut(cut),
        Err(Failure::Unknown),
        "learning outcome is ambiguous"
    );
    assert_eq!(leader.head().slot, 0);
    assert_eq!(leader.read(0, Read::View(0, None)), Err(Failure::Unknown));
    txs
}

#[test]
fn ambiguous_loss_of_learning_recovers_exactly_on_a_rotated_pair() {
    for lose_reply in [false, true] {
        let d = Domain::new();
        let base = d.reopen(3, 7, 7);
        let net = TestNet {
            mask: 3,
            learn: if lose_reply { 7 } else { 0 },
            ..base.clone()
        };
        let txs = if lose_reply {
            let leader = Leader::elect(d.cfg, 1, DropLearnReply(net.clone())).unwrap();
            ambiguous_publish(leader)
        } else {
            let leader = Leader::elect(d.cfg, 1, net.clone()).unwrap();
            ambiguous_publish(leader)
        };
        for i in 0..2 {
            let r = base.peers[i].lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!(s.head.slot, if lose_reply { 8 } else { 0 }, "member {i}");
            assert_eq!(s.pending.is_some(), !lose_reply, "member {i}");
        }
        drop(net);
        drop(base);

        let rotated = d.reopen(6, 7, 7);
        let mut recovered = Leader::elect(d.cfg, 2, rotated.clone()).unwrap();
        assert_eq!(recovered.head().slot, 8);
        for i in [1usize, 2] {
            let r = rotated.peers[i].lock().unwrap();
            assert_eq!(r.snapshot().unwrap().head.slot, 8, "member {i}");
            assert!(r.snapshot().unwrap().pending.is_none(), "member {i}");
        }
        let mut outcomes = Vec::new();
        for chunk in txs.chunks(4) {
            let batch = recovered.certify(Mode::Ordered, chunk).unwrap();
            assert_eq!(batch.reused, vec![true; chunk.len()]);
            outcomes.extend(batch.outcomes);
        }
        assert_eq!(
            outcomes
                .iter()
                .map(|d| d.receipt.sequence)
                .collect::<Vec<_>>(),
            (1..=8).collect::<Vec<_>>()
        );
        assert!(outcomes.iter().all(|d| d.verdict == Verdict::Committed));
        assert_eq!(
            recovered.head().slot,
            8,
            "no lost acknowledgement is repeated"
        );
    }
}

#[test]
fn native_overlay_is_term_local_on_members_zero_and_one_and_retires_on_rotation() {
    let d = Domain::new();
    let mut p0 = d.open(0);
    p0.enable_online_index(Serving::Native(indexed::native::Policy::Adaptive))
        .unwrap();
    let mut p1 = d.open(1);
    p1.enable_online_index(Serving::Native(indexed::native::Policy::Adaptive))
        .unwrap();
    let mut p2 = d.open(2);
    assert!(
        p2.enable_online_index(Serving::Native(indexed::native::Policy::Adaptive))
            .is_err(),
        "member two is outside the [0,1] overlay"
    );
    let net = net_from([p0, p1, p2], 3, 7, 7);
    assert_eq!(native_queries(&net, 2), None);
    let mut leader = Leader::elect(d.cfg, 1, net.clone()).unwrap();
    let mut oracle = Oracle::new();
    let first = window(&leader, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
    let batch = publish_checked(&mut leader, &first, 1);
    oracle.apply_outcomes(0, &first, &batch.outcomes);
    flush(&net);
    let v8 = view_of(&leader);
    let q = query("alpha", 0, 40);
    let page = rank_routed(&leader, &net, 0, v8.clone(), q.clone(), 64);
    oracle.assert_hits(&page, &q);
    assert_eq!(audit_ok(&net, 0).len(), 1);
    assert_eq!(audit_ok(&net, 1).len(), 1);
    assert!(matches!(audit(&net, 2), Err(Failure::Unavailable)));
    assert_eq!(
        native_queries(&net, 1).unwrap(),
        0,
        "read routed to member zero"
    );
    drop(leader);

    let rotated = TestNet {
        mask: 6,
        ..net.clone()
    };
    let mut leader = Leader::elect(d.cfg, 2, rotated.clone()).unwrap();
    assert_eq!(leader.head().slot, 8);
    assert_eq!(
        native_queries(&net, 1),
        None,
        "term change retires member one"
    );
    assert!(matches!(audit(&net, 1), Err(Failure::Unavailable)));
    assert_eq!(native_queries(&net, 2), None);
    assert!(matches!(audit(&net, 2), Err(Failure::Unavailable)));
    {
        let mut r = net.peers[1].lock().unwrap();
        assert!(
            r.enable_online_index(Serving::Native(indexed::native::Policy::Adaptive))
                .is_err()
        );
    }
    flush(&net);
    let o8 = oracle.clone();
    let second = window(&leader, [200, 201, 202, 203, 204, 205, 206, 207], 30, 1);
    let batch = publish_checked(&mut leader, &second, 9);
    oracle.apply_outcomes(0, &second, &batch.outcomes);
    flush(&net);
    let v16 = view_of(&leader);
    let before = [native_queries(&net, 0), native_queries(&net, 1)];
    let q = query("beta", 0, 40);
    let page = read_page(&leader, 0, v16.clone(), q.clone(), None, 64).unwrap();
    oracle.assert_hits(&page, &q);
    assert_eq!([native_queries(&net, 0), native_queries(&net, 1)], before);
    for i in 0..3 {
        assert_eq!(native_queries(&net, i).is_none(), i != 0);
    }
    let historical = at_cut(&leader, 0, 0, 8);
    let q = query("alpha", 0, 40);
    let page = read_page(&leader, 0, historical, q.clone(), None, 64).unwrap();
    o8.assert_hits(&page, &q);
    drop(leader);

    let all = TestNet {
        mask: 7,
        ..net.clone()
    };
    let leader = Leader::elect(d.cfg, 3, all).unwrap();
    assert_eq!(leader.head().slot, 16);
    for i in 0..3 {
        assert_eq!(
            native_queries(&net, i),
            None,
            "no stale [0,1] selection at {i}"
        );
        assert!(matches!(audit(&net, i), Err(Failure::Unavailable)));
    }
    let q = query("beta", 0, 40);
    let page = read_page(&leader, 0, v16, q.clone(), None, 64).unwrap();
    oracle.assert_hits(&page, &q);
}
