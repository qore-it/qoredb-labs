use super::*;
use branches::{Action, Edit, View, Write};
use std::sync::{Arc, Mutex};

mod causal;
mod closure;
mod cohort;
mod cut;
mod interactive;
mod layout;
mod lifecycle;
mod native;
mod owner;
mod recheck;
mod resident;
mod staged;
mod vote;
mod wave;

#[derive(Clone)]
pub(super) struct TestNet {
    pub(super) peers: Arc<[Mutex<Replica>; 3]>,
    pub(super) mask: u8,
    pub(super) accept: u8,
    pub(super) learn: u8,
}

impl Network for TestNet {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let mask = if p.is_accept() {
            self.accept
        } else if p.is_learning() {
            self.learn
        } else {
            7
        };
        if self.mask & mask & (1 << id) == 0 {
            return None;
        }
        Some(self.peers[id as usize].lock().unwrap().handle(p.clone()))
    }
}

pub(super) fn fixture(test: impl FnOnce(Config, TestNet, &Path)) {
    let t = tempfile::tempdir().unwrap();
    let base = t.path().join("voters");
    let cfg = bootstrap(&base, Design::Complete, [0, 1, 2]).unwrap();
    let peers = std::array::from_fn(|i| {
        Mutex::new(Replica::open(&base.join(i.to_string()), cfg, i as u8).unwrap())
    });
    test(
        cfg,
        TestNet {
            peers: Arc::new(peers),
            mask: 7,
            accept: 7,
            learn: 7,
        },
        &base,
    );
}

fn view(l: &Leader<TestNet>) -> View {
    let Answer::View(v) = l.read(0, Read::View(0, None)).unwrap() else {
        panic!()
    };
    v
}

fn write(base: View, id: u64) -> Command {
    Command {
        actor: 0,
        request: Request {
            id,
            base,
            action: Action::Update(vec![Write {
                key: 1,
                time: 5,
                edit: Edit::Put(id.to_string()),
            }]),
        },
    }
}

#[test]
fn competing_isolated_vote_loses_to_higher_accepted_ballot() {
    fixture(|cfg, net, _| {
        let mut first = Leader::elect(
            cfg,
            1,
            TestNet {
                accept: 1,
                ..net.clone()
            },
        )
        .unwrap();
        let base = view(&first);
        let red = write(base.clone(), 101);
        let blue = write(base, 102);
        assert_eq!(first.commit(&red), Err(Failure::Unknown));
        assert_eq!(first.read(0, Read::View(0, None)), Err(Failure::Unknown));
        let mut second = Leader::elect(
            cfg,
            2,
            TestNet {
                mask: 6,
                learn: 0,
                ..net.clone()
            },
        )
        .unwrap();
        assert_eq!(second.commit(&blue), Err(Failure::Unknown));
        let mut third = Leader::elect(cfg, 3, TestNet { mask: 3, ..net }).unwrap();
        assert_eq!(third.head().slot, 1);
        assert_eq!(third.commit(&blue).unwrap().sequence, 1);
        assert_eq!(
            third.commit(&red),
            Err(Failure::Rejected(branches::Error::Conflict))
        );
        assert_eq!(third.head().slot, 1);
    });
}

#[test]
fn majority_knowledge_supersedes_a_lone_unchosen_tail() {
    fixture(|cfg, net, _| {
        let mut first = Leader::elect(
            cfg,
            1,
            TestNet {
                accept: 1,
                ..net.clone()
            },
        )
        .unwrap();
        let base = view(&first);
        let x = write(base.clone(), 11);
        let y = write(base, 12);
        assert_eq!(first.commit(&x), Err(Failure::Unknown));
        let mut second = Leader::elect(
            cfg,
            2,
            TestNet {
                mask: 6,
                ..net.clone()
            },
        )
        .unwrap();
        let receipt = second.commit(&y).unwrap();
        let mut third = Leader::elect(
            cfg,
            3,
            TestNet {
                mask: 3,
                ..net.clone()
            },
        )
        .unwrap();
        assert_eq!(third.commit(&y), Ok(receipt));
        assert_eq!(second.read(0, Read::View(0, None)), Err(Failure::NoQuorum));
        let local = net.peers[0].lock().unwrap().snapshot().unwrap();
        assert_eq!(local.work.copied, 1);
        assert_eq!(local.head, *third.head());
    });
}

#[test]
fn same_term_cannot_choose_two_values_or_learn_on_duplicate_votes() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let base = view(&l);
        let ask = |call| {
            net.send(
                0,
                &Packet {
                    member: 0,
                    term: 1,
                    config: cfg,
                    call,
                },
            )
            .unwrap()
            .value
        };
        let Value::Voted(chosen) =
            ask(Call::Accept(l.head().clone(), write(base.clone(), 7))).unwrap()
        else {
            panic!()
        };
        assert!(matches!(
            ask(Call::Accept(l.head().clone(), write(base, 8))),
            Err(Failure::Stale)
        ));
        assert!(matches!(
            ask(Call::Learn(chosen, [0, 0])),
            Err(Failure::Stale)
        ));
        assert_eq!(
            net.peers[0].lock().unwrap().snapshot().unwrap().head.slot,
            0
        );
        assert!(matches!(Leader::elect(cfg, 1, net), Err(Failure::NoQuorum)));
    });
}

#[test]
fn recovery_rejects_a_gap_and_never_admits_a_ninth_missing_decision() {
    fixture(|cfg, net, _| {
        let mut leader = Leader::elect(
            cfg,
            1,
            TestNet {
                mask: 3,
                ..net.clone()
            },
        )
        .unwrap();
        for i in 1..=9 {
            leader.commit(&write(view(&leader), i)).unwrap();
        }
        let delayed = write(view(&leader), 10);
        let lagging = TestNet {
            mask: 6,
            ..net.clone()
        };
        assert!(matches!(
            Leader::elect(cfg, 2, lagging),
            Err(Failure::Limit)
        ));
        let fake = Packet {
            config: cfg,
            term: 2,
            member: 2,
            call: Call::CatchUp(Record {
                prior: leader.head().clone(),
                command: delayed,
                votes: [0, 1],
            }),
        };
        assert!(net.send(2, &fake).unwrap().fenced());
        let ok = Leader::elect(cfg, 3, net).unwrap();
        assert_eq!(ok.head().slot, 9);
    });
}

#[test]
fn require_distinct_failure_domains_and_verified_replacement() {
    let t = tempfile::tempdir().unwrap();
    assert_eq!(
        bootstrap(&t.path().join("invalid"), Design::Complete, [5, 5, 6]),
        Err(Failure::Invalid)
    );
    fixture(|cfg, net, base| {
        let mut l = Leader::elect(
            cfg,
            1,
            TestNet {
                accept: 1,
                ..net.clone()
            },
        )
        .unwrap();
        assert_eq!(l.commit(&write(view(&l), 9)), Err(Failure::Unknown));
        drop(l);
        drop(net);
        let a = base.join("0");
        let b = base.join("1");
        let target = base.join("not-ready");
        let copies = base.join("snapshots");
        assert!(matches!(
            replace(cfg, [(0, &a), (1, &b)], 2, &target, &copies),
            Err(Failure::Unknown)
        ));
        assert!(!target.exists());
        assert!(matches!(
            replace(cfg, [(0, &a), (0, &a)], 1, &target, &copies),
            Err(Failure::Invalid)
        ));
        assert!(matches!(Replica::open(&a, cfg, 1), Err(Failure::Stale)));
    });
}

#[test]
fn opening_a_projection_alone_cannot_bypass_the_read_quorum() {
    fixture(|cfg, net, base| {
        let mut leader = Leader::elect(cfg, 7, net.clone()).unwrap();
        let first = write(view(&leader), 15);
        leader.commit(&first).unwrap();
        drop(leader);
        drop(net);
        let root = base.join("0");
        let local = storage::Local::open(&root.join("data")).unwrap();
        assert!(matches!(
            branches::BranchStore::recover(&root.join("view"), local, 0),
            Err(branches::Error::Storage(crate::handoff::Fault::Scope))
        ));
        let mut restarted = Replica::open(&root, cfg, 0).unwrap();
        let late = Packet {
            config: cfg,
            member: 0,
            term: 6,
            call: Call::Promise,
        };
        assert!(restarted.handle(late).fenced());
        assert_eq!(restarted.snapshot().unwrap().term, 7);
    });
}

#[test]
fn an_intact_projection_does_not_excuse_a_lost_authoritative_part() {
    for design in [Design::Detached, Design::Participant] {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("cluster");
        let cfg = bootstrap(&root, design, [0, 1, 2]).unwrap();
        let peers = std::array::from_fn(|i| {
            Mutex::new(Replica::open(&root.join(i.to_string()), cfg, i as u8).unwrap())
        });
        let mut l = Leader::elect(
            cfg,
            1,
            TestNet {
                peers: Arc::new(peers),
                mask: 7,
                accept: 7,
                learn: 7,
            },
        )
        .unwrap();
        l.commit(&write(view(&l), 9)).unwrap();
        drop(l);
        let member = root.join("0");
        let left = member.join("data/l");
        std::fs::remove_dir_all(&left).unwrap();
        drop(crate::handoff::owner::Owner::create(&left).unwrap());
        assert!(matches!(
            Replica::open(&member, cfg, 0),
            Err(Failure::Unavailable)
        ));
    }
}

#[test]
fn local_replay_and_remote_catch_up_share_the_eight_decision_budget() {
    fixture(|cfg, net, base| {
        let all = Leader::elect(cfg, 1, net.clone()).unwrap();
        let empty = view(&all);
        drop(all);
        drop(net);
        let source = base.join("2/view");
        let image = base.join("old-view");
        let opts = crate::backup::BackupOptions::default();
        crate::backup::backup(&source, &image, opts).unwrap();
        let reopen = || TestNet {
            peers: Arc::new(std::array::from_fn(|i| {
                Mutex::new(Replica::open(&base.join(i.to_string()), cfg, i as u8).unwrap())
            })),
            mask: 7,
            accept: 7,
            learn: 7,
        };
        let mut l = Leader::elect(cfg, 2, reopen()).unwrap();
        l.commit(&write(empty, 1)).unwrap();
        drop(l);
        let mut leader = Leader::elect(
            cfg,
            3,
            TestNet {
                mask: 3,
                ..reopen()
            },
        )
        .unwrap();
        for i in 2..=9 {
            leader.commit(&write(view(&leader), i)).unwrap();
        }
        drop(leader);
        std::fs::remove_dir_all(&source).unwrap();
        crate::backup::restore(&image, &source, opts).unwrap();
        let lagging = TestNet {
            mask: 6,
            ..reopen()
        };
        assert_eq!(
            lagging.peers[2]
                .lock()
                .unwrap()
                .snapshot()
                .unwrap()
                .work
                .replayed,
            1
        );
        assert!(matches!(
            Leader::elect(cfg, 4, lagging),
            Err(Failure::Limit)
        ));
    });
}
