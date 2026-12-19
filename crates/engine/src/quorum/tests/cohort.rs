use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone)]
struct Trace {
    net: TestNet,
    counts: Arc<[AtomicUsize; 4]>,
    interrupt: Option<usize>,
}

impl Trace {
    fn without_third(net: &TestNet) -> Self {
        Self {
            net: TestNet {
                mask: 3,
                ..net.clone()
            },
            counts: Arc::default(),
            interrupt: None,
        }
    }
    fn take(&self) -> [usize; 4] {
        std::array::from_fn(|n| self.counts[n].swap(0, Ordering::SeqCst))
    }
}

impl Network for Trace {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let field = match p.call {
            Call::Inspect if id == 2 => 1,
            Call::Inspect => 0,
            Call::Read(_, _, Read::View(..)) => 2,
            Call::Observe(..) => 3,
            _ => return self.net.send(id, p),
        };
        let n = self.counts[field].fetch_add(1, Ordering::SeqCst);
        if field == 2 && self.interrupt == Some(n) {
            Leader::elect(p.config, p.term + 1, self.net.clone()).unwrap();
        }
        self.net.send(id, p)
    }
}

#[test]
fn only_already_pending_views_share_inspect_and_replay_identically() {
    fixture(|cfg, net, _| {
        for peer in net.peers.iter() {
            peer.lock().unwrap().use_closure(Closure::Carry).unwrap();
        }
        let wire = Trace::without_third(&net);
        let mut leader = Leader::elect(cfg, 1, wire.clone()).unwrap();
        let mut seed = leader.begin(0, 0, 1).unwrap();
        seed.put(1, 1, "prior").unwrap();
        let start = leader.prepare_cut(CutMode::InlineSeal, &[seed]).unwrap();
        leader.publish_cut(start).unwrap();
        for peer in &net.peers[..2] {
            peer.lock().unwrap().flush_projection().unwrap();
        }
        wire.take();
        let mut first = leader.begin(0, 0, 2).unwrap();
        let previous = leader
            .point(&mut first, 1, Select::Latest)
            .unwrap()
            .document
            .unwrap();
        let Edit::Put(value) = previous.edit else {
            panic!("missing predecessor")
        };
        first.put(2, 2, &value).unwrap();
        assert_eq!(wire.take(), [4, 2, 1, 1]);
        let ids = [3, 4, 5, 6, 7, 8, 9];
        let scalar: Vec<_> = ids
            .iter()
            .map(|&id| leader.begin(0, 0, id).unwrap())
            .collect();
        let before = wire.take();
        let grouped = leader.begin_group(0, 0, &ids).unwrap();
        let after = wire.take();
        assert_eq!(before, [14, 7, 7, 0]);
        assert_eq!(after, [2, 1, 7, 0]);
        assert_eq!(encode(&grouped).unwrap(), encode(&scalar).unwrap());
        let assemble = |rest: Vec<Transaction>| {
            let mut all = vec![first.clone()];
            for mut t in rest {
                t.put(t.id() as u8, 2, "independent").unwrap();
                all.push(t);
            }
            all
        };
        let window = assemble(grouped);
        let cut = leader.prepare_cut(CutMode::InlineSeal, &window).unwrap();
        let original = leader.publish_cut(cut).unwrap();
        assert_eq!(leader.head().slot, 9);
        assert_eq!(original.reused, [false; 8]);
        assert!(
            original
                .outcomes
                .iter()
                .all(|d| d.verdict == Verdict::Committed)
        );
        for peer in &net.peers[..2] {
            peer.lock().unwrap().flush_projection().unwrap();
        }
        let replay = assemble(scalar);
        for (batch, want) in replay
            .chunks(tx::MAX_BATCH)
            .zip(original.outcomes.chunks(tx::MAX_BATCH))
        {
            let retried = leader.certify(Mode::Ordered, batch).unwrap();
            assert_eq!(retried.outcomes, want);
            assert_eq!(retried.reused, vec![true; batch.len()]);
        }
        let mut changed = replay[1].clone();
        changed.put(50, 3, "changed").unwrap();
        assert_eq!(
            leader.certify(Mode::Ordered, &[changed]),
            Err(Failure::Rejected(branches::Error::Mismatch))
        );
        assert_eq!(leader.head().slot, 9);
        wire.take();
        let late = leader.begin_group(0, 0, &[10]).unwrap();
        assert_eq!(late[0].view().cut.through, 9);
        assert_eq!(wire.take(), [2, 1, 1, 0]);
        let point = leader
            .read(0, Read::Point(late[0].view().clone(), 2, Select::Latest))
            .unwrap();
        let Answer::Point(point) = point else {
            panic!("wrong point")
        };
        assert_eq!(point.document.unwrap().edit, Edit::Put("prior".into()));
        println!("pending=7 scalar={before:?} grouped={after:?} applied=8 replayed=8");
    });
}

#[test]
fn term_change_mid_group_exposes_no_partial_result() {
    fixture(|cfg, net, _| {
        let mut wire = Trace::without_third(&net);
        wire.interrupt = Some(1);
        let leader = Leader::elect(cfg, 1, wire.clone()).unwrap();
        wire.take();
        let denied = leader.begin_group(0, 0, &[10, 11, 12]).unwrap_err();
        assert_eq!(denied, Failure::NoQuorum);
        assert_eq!(wire.take(), [2, 1, 3, 0]);
        assert_eq!(
            leader.begin_group(0, 0, &[13]).unwrap_err(),
            Failure::NoQuorum
        );
        assert_eq!(wire.take(), [2, 1, 0, 0]);
    });
}

#[test]
fn malformed_and_unconfirmed_groups_cannot_issue_reads() {
    fixture(|cfg, net, _| {
        let wire = Trace::without_third(&net);
        let mut leader = Leader::elect(cfg, 1, wire.clone()).unwrap();
        wire.take();
        for ids in [&[][..], &[1, 2, 3, 4, 5, 6, 7, 8, 9]] {
            assert_eq!(leader.begin_group(0, 0, ids).unwrap_err(), Failure::Limit);
        }
        for ids in [[1, 0], [1, 1]] {
            assert_eq!(
                leader.begin_group(0, 0, &ids).unwrap_err(),
                Failure::Invalid
            );
        }
        assert_eq!(wire.take(), [0; 4]);
        assert_eq!(
            leader
                .begin_group(0, 0, &[1, 2, 3, 4, 5, 6, 7, 8])
                .unwrap()
                .len(),
            8
        );
        assert_eq!(wire.take(), [2, 1, 8, 0]);
        let first = leader.begin_group(0, 0, &[11, 12]).unwrap();
        let mut proposal = first[0].clone();
        proposal.put(3, 1, "a").unwrap();
        let broken = TestNet {
            learn: 0,
            ..net.clone()
        };
        let mut other = Leader::elect(cfg, 2, broken).unwrap();
        assert_eq!(
            other.certify(Mode::Ordered, &[proposal]),
            Err(Failure::Unknown)
        );
        assert_eq!(
            other.begin_group(0, 0, &[1, 2]).unwrap_err(),
            Failure::Unknown
        );
        assert_eq!(
            leader.begin_group(0, 0, &[1, 2]).unwrap_err(),
            Failure::NoQuorum
        );
        assert_eq!(leader.certify(Mode::Serial, &first), Err(Failure::NoQuorum));
    });
}

#[test]
fn new_head_and_policy_require_a_fresh_authorized_group() {
    fixture(|cfg, net, _| {
        let mut l = Leader::elect(cfg, 1, net).unwrap();
        let mut prior = l.begin_group(0, 0, &[11, 12]).unwrap();
        let mut fork = write(view(&l), 1);
        fork.request.action = Action::Fork { child: 1, owner: 5 };
        l.commit(&fork).unwrap();
        assert!(l.begin_group(0, 1, &[20, 21]).is_err());
        let private = l.begin_group(5, 1, &[30, 31]).unwrap();
        assert!(
            private
                .iter()
                .all(|x| x.view().cut.through == 1 && x.view().branch == 1)
        );
        let mut deny = write(view(&l), 2);
        deny.request.action = Action::Policy(branches::Rule::Deny(2, true));
        l.commit(&deny).unwrap();
        assert_eq!(
            l.point(&mut prior[0], 2, Select::Latest),
            Err(Failure::Rejected(branches::Error::Stale))
        );
        assert!(matches!(
            l.prepare_cut(CutMode::InlineSeal, &private),
            Err(Failure::Stale)
        ));
        let mut later = l.begin_group(0, 0, &[40, 41]).unwrap();
        assert!(later.iter().all(|t| t.view().policy == 2));
        assert_eq!(
            l.point(&mut later[1], 2, Select::Latest),
            Err(Failure::Rejected(branches::Error::Forbidden))
        );
    });
}
