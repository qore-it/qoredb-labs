use super::*;
use Recheck::{Delta, Probe};

#[derive(Clone)]
struct Measured {
    net: TestNet,
    reads: Arc<Mutex<[Option<CheckWork>; 3]>>,
}
impl Measured {
    fn new(net: TestNet) -> Self {
        for voter in net.peers.iter() {
            voter.lock().unwrap().use_closure(Closure::Carry).unwrap();
        }
        Self {
            net,
            reads: Default::default(),
        }
    }
    fn flush(&self) {
        for voter in self.net.peers.iter() {
            voter.lock().unwrap().flush_projection().unwrap();
        }
    }
    fn costs(&self) -> [CheckWork; 3] {
        self.reads.lock().unwrap().map(Option::unwrap)
    }
}

impl Network for Measured {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        if id == 2 && matches!(p.call, Call::Precheck(..)) {
            return None;
        }
        let mut voter = self.net.peers[usize::from(id)].lock().unwrap();
        let before = voter.validation_probes();
        let r = voter.handle(p.clone());
        if let Some(stats) = voter.last_check() {
            assert_eq!(voter.validation_probes() - before, stats.rereads);
            self.reads.lock().unwrap()[usize::from(id)] = Some(stats);
        }
        Some(r)
    }
}

#[test]
fn two_warm_voters_agree_with_a_cold_voter_after_an_intervening_draft() {
    for mode in [Probe, Delta] {
        fixture(|cfg, net, _| {
            let net = Measured::new(net);
            let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
            let mut group: Vec<_> = (0..8)
                .map(|i| {
                    let mut tx = l.begin(0, 0, 100 + i).unwrap();
                    let sel = if i < 4 {
                        Select::Latest
                    } else {
                        Select::Effective(1)
                    };
                    assert!(l.range(&mut tx, 40, 56, sel).unwrap().items.is_empty());
                    tx.put(i as u8, 3, "guarded").unwrap();
                    tx
                })
                .collect();
            let work = l.precheck_window(&group).unwrap();
            assert_eq!((work.probes, work.hits), (32, 96));
            assert!(
                net.net
                    .peers
                    .iter()
                    .all(|p| p.lock().unwrap().snapshot().unwrap().work.votes == 0)
            );
            let mut other = l.begin(0, 0, 1).unwrap();
            other.put(41, 2, "later").unwrap();
            l.certify_window_with(WindowMode::BallotDraft, &[other])
                .unwrap();
            net.flush();
            group.reverse();
            let result = l.certify_prechecked(mode, &group).unwrap();
            let (kept, rejected) = result.outcomes.split_at(4);
            assert!(kept.iter().all(|d| d.verdict == Verdict::Committed));
            assert!(rejected.iter().all(|d| d.verdict == Verdict::Conflict));
            let [a, b, c] = net.costs();
            assert_eq!(a, b);
            assert_eq!(
                a,
                CheckWork {
                    reused: true,
                    positions: 1,
                    writes: 1,
                    touched: 2,
                    changed: 1,
                    rereads: if mode == Probe { 2 } else { 0 },
                    bindings: 4
                }
            );
            assert_eq!(
                c,
                CheckWork {
                    rereads: 32,
                    ..CheckWork::default()
                }
            );
            let mut again = Leader::elect(cfg, 2, net).unwrap();
            for (inputs, expected) in group.chunks(4).zip(result.outcomes.chunks(4)) {
                let retry = again.certify(Mode::Ordered, inputs).unwrap();
                assert_eq!(retry.reused, [true; 4]);
                assert_eq!(retry.outcomes, expected);
            }
        });
    }
}

#[test]
fn only_committed_writes_reach_later_guards_and_the_final_order_controls_the_binding() {
    fixture(|cfg, net, _| {
        let net = Measured::new(net);
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut a = l.begin(0, 0, 100).unwrap();
        a.insert(3, 10, "first").unwrap();
        let mut b = l.begin(0, 0, 101).unwrap();
        l.point(&mut b, 3, Select::Latest).unwrap();
        b.put(4, 1, "second").unwrap();
        let mut c = l.begin(0, 0, 102).unwrap();
        c.insert(4, 2, "third").unwrap();
        let mut target = [a, b, c];
        l.precheck_window(&target).unwrap();
        let mut first = l.begin(0, 0, 1).unwrap();
        first.put(19, 1, "won").unwrap();
        let mut other = l.begin(0, 0, 2).unwrap();
        l.point(&mut other, 19, Select::Latest).unwrap();
        other.put(3, 1, "phantom").unwrap();
        let race = l.certify(Mode::Ordered, &[first, other]).unwrap();
        assert_eq!(race.outcomes[1].verdict, Verdict::Conflict);
        net.flush();
        target.swap(0, 1);
        let result = l.certify_prechecked(Delta, &target).unwrap();
        assert_eq!(
            result
                .outcomes
                .iter()
                .map(|d| d.verdict)
                .collect::<Vec<_>>(),
            [Verdict::Committed, Verdict::Committed, Verdict::Exists]
        );
        let [a, b, _] = net.costs();
        assert_eq!(a, b);
        assert_eq!((a.positions, a.writes, a.touched, a.bindings), (2, 1, 0, 1));
        assert_eq!(
            l.certify(Mode::Ordered, &target).unwrap().outcomes,
            result.outcomes
        );
    });
}

#[test]
fn forked_history_ignores_new_parent_writes_but_policy_invalidates_every_cache() {
    fixture(|cfg, net, _| {
        let net = Measured::new(net);
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut fork = write(l.begin(0, 0, 1).unwrap().view().clone(), 1);
        fork.request.action = Action::Fork {
            child: 7,
            owner: 22,
        };
        l.commit(&fork).unwrap();
        net.flush();
        let mut t = l.begin(22, 7, 2).unwrap();
        l.point(&mut t, 1, Select::Latest).unwrap();
        t.insert(1, 2, "child").unwrap();
        l.precheck_window(std::slice::from_ref(&t)).unwrap();
        l.commit(&write(l.begin(0, 0, 3).unwrap().view().clone(), 3))
            .unwrap();
        net.flush();
        let answer = l.certify_prechecked(Delta, &[t]).unwrap();
        assert_eq!(answer.outcomes[0].verdict, Verdict::Committed);
        let s = net.costs()[0];
        assert!(s.reused && s.writes == 1 && s.touched == 0);
        net.flush();
        let mut erase = write(l.begin(0, 0, 4).unwrap().view().clone(), 4);
        erase.request.action = Action::Policy(branches::Rule::Erase(1));
        let mut t = l.begin(22, 7, 5).unwrap();
        t.put(1, 2, "forbidden").unwrap();
        l.precheck_window(std::slice::from_ref(&t)).unwrap();
        l.commit(&erase).unwrap();
        net.flush();
        let d = l.certify_prechecked(Delta, &[t]).unwrap();
        assert_eq!(d.outcomes[0].verdict, Verdict::Policy);
        assert_eq!(net.costs(), [CheckWork::default(); 3]);
    });
}

#[test]
fn substitution_election_and_excess_history_require_a_full_check() {
    for scenario in 0..3 {
        fixture(|cfg, net, _| {
            let net = Measured::new(net);
            let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
            let mut t = l.begin(0, 0, 100).unwrap();
            l.point(&mut t, 4, Select::Latest).unwrap();
            l.precheck_window(std::slice::from_ref(&t)).unwrap();
            match scenario {
                0 => t.put(7, 1, "finished late").unwrap(),
                1 => l = Leader::elect(cfg, 2, net.clone()).unwrap(),
                _ => {
                    for n in 1..=9 {
                        let cmd = write(l.begin(0, 0, n).unwrap().view().clone(), n);
                        l.commit(&cmd).unwrap();
                        if n == 8 {
                            net.flush();
                        }
                    }
                }
            }
            net.flush();
            l.certify_prechecked(Delta, &[t]).unwrap();
            assert_eq!(
                net.costs(),
                [CheckWork {
                    rereads: 1,
                    ..CheckWork::default()
                }; 3]
            );
        });
    }
}

#[test]
fn a_request_claimed_since_precheck_is_not_fresh() {
    fixture(|cfg, net, _| {
        let net = Measured::new(net);
        let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut t = l.begin(0, 0, 101).unwrap();
        t.put(2, 1, "mine").unwrap();
        let req = [t];
        l.precheck_window(&req).unwrap();
        let first = l.certify(Mode::Ordered, &req).unwrap();
        net.flush();
        assert_eq!(l.certify_prechecked(Delta, &req), Err(Failure::Unknown));
        let mut fresh = Leader::elect(cfg, 2, net).unwrap();
        assert_eq!(fresh.head().slot, 1);
        let retry = fresh.certify(Mode::Ordered, &req).unwrap();
        assert_eq!(retry.reused, [true]);
        assert_eq!(retry.outcomes, first.outcomes);
    });
}
