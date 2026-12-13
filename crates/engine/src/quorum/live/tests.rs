use super::*;
use branches::{Action, Edit, Write};
use std::sync::Mutex;
mod cohort;

const CAP: Capacity = Capacity {
    available_bytes: 2 * MAX_PIECE as u64,
    incoming_bytes: MAX_PIECE as u64,
    installs: 2,
    arrivals: 1,
};

struct Pair([Mutex<Replica>; 2]);

impl Network for &Pair {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        Some(
            self.0
                .get(id.checked_sub(1)? as usize)?
                .lock()
                .unwrap()
                .handle(p.clone()),
        )
    }
}

fn fill(cfg: Config, donors: [Replica; 2], term: u64, n: u64) -> [Replica; 2] {
    let pair = Pair(donors.map(Mutex::new));
    let mut leader = Leader::elect(cfg, term, &pair).unwrap();
    for _ in 0..n {
        let Answer::View(base) = leader.read(0, Read::View(0, None)).unwrap() else {
            panic!("missing view")
        };
        let id = leader.head().slot + 1;
        leader
            .commit(&Command {
                actor: 0,
                request: Request {
                    id,
                    base,
                    action: Action::Update(vec![Write {
                        key: 2,
                        time: id as i64,
                        edit: Edit::Put(format!("red blue {id}")),
                    }]),
                },
            })
            .unwrap();
    }
    pair.0.map(|m| m.into_inner().unwrap())
}

fn fixture(f: impl FnOnce(&Path, Config, [Replica; 2], Learner, Window)) {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().join("domain");
    let cfg = bootstrap(&root, [11, 22, 33]).unwrap();
    std::fs::remove_dir_all(root.join("0")).unwrap();
    let donors = fill(
        cfg,
        [1, 2].map(|i| Replica::open(&root.join(i.to_string()), cfg, i).unwrap()),
        1,
        3,
    );
    let target = Learner::open(&root.join("learner"), cfg).unwrap();
    let cut = Window::pin(donors.each_ref(), target.base().unwrap(), 0, CAP).unwrap();
    f(&root, cfg, donors, target, cut);
}

fn copy(donors: &mut [Replica; 2], target: &mut Learner, cut: &Window) {
    target.begin(cut).unwrap();
    for i in cut.base.head.slot + 1..=cut.through.slot {
        let materialize = i % 2 == 1;
        let p = donors[i as usize % 2].export(cut, i, materialize).unwrap();
        target.install(&p, materialize).unwrap();
    }
    assert_eq!(target.base().unwrap().head, cut.through);
}

#[test]
fn admission_counts_both_capacity_and_membership() {
    fixture(|_, _, donors, t, _| {
        let pin = |cap| Window::pin(donors.each_ref(), t.base().unwrap(), 0, cap);
        for rate in [CAP.available_bytes, CAP.available_bytes + 1] {
            assert_eq!(
                pin(Capacity {
                    incoming_bytes: rate,
                    ..CAP
                }),
                Err(Failure::Limit)
            );
        }
        for rate in [CAP.installs, CAP.installs + 1] {
            assert_eq!(
                pin(Capacity {
                    arrivals: rate,
                    ..CAP
                }),
                Err(Failure::Limit)
            );
        }
        assert_eq!(
            Window::pin([&donors[0], &donors[0]], t.base().unwrap(), 0, CAP),
            Err(Failure::NoQuorum)
        );
        assert_eq!(
            Window::pin(donors.each_ref(), t.base().unwrap(), 1, CAP),
            Err(Failure::Stale)
        );
        let mut base = t.base().unwrap();
        base.config.placement.swap(1, 2);
        assert_eq!(
            Window::pin(donors.each_ref(), base, 0, CAP),
            Err(Failure::Stale)
        );
    });
}

#[test]
fn a_target_is_not_an_alternate_voter_even_after_catch_up() {
    fixture(|root, cfg, mut donors, mut t, cut| {
        copy(&mut donors, &mut t, &cut);
        assert_eq!(t.snapshot().unwrap().work.votes, 0);
        for member in 0..=LEARNER {
            assert!(
                t.node
                    .handle(Packet {
                        config: cfg,
                        member,
                        term: 2,
                        call: Call::Promise
                    })
                    .fenced()
            );
        }
        drop(t);
        for member in 0..=LEARNER {
            assert!(matches!(
                Replica::open(&root.join("learner"), cfg, member),
                Err(Failure::Stale)
            ));
        }
    });
}

#[test]
fn a_piece_is_bound_to_one_prefix_and_target() {
    fixture(|_, _, mut d, mut t, w| {
        let mut altered = w.clone();
        altered.base.id.0[0] ^= 1;
        assert_eq!(t.begin(&altered), Err(Failure::Stale));
        let wrong = d[0].export(&altered, 1, false).unwrap();
        let mut p = d[1].export(&w, 1, false).unwrap();
        assert_eq!(t.install(&p, false), Err(Failure::Invalid));
        t.begin(&w).unwrap();
        assert_eq!(t.install(&wrong, false), Err(Failure::Stale));
        assert_eq!(
            t.install(&d[0].export(&w, 2, true).unwrap(), true),
            Err(Failure::Stale)
        );
        assert!(matches!(d[0].export(&w, 4, true), Err(Failure::Invalid)));
        assert_eq!(t.install(&p, true), Err(Failure::Invalid));
        let mut bad = p.clone();
        bad.record.command.request.id = 77;
        assert_eq!(t.install(&bad, false), Err(Failure::Corrupt));
        bad.record.command.request.action = Action::Update(vec![Write {
            key: 2,
            time: 10,
            edit: Edit::Put("x".repeat(MAX_PIECE)),
        }]);
        assert_eq!(t.install(&bad, false), Err(Failure::Limit));
        let mut bad = d[0].export(&w, 1, true).unwrap();
        bad.image = d[0].export(&w, 2, true).unwrap().image;
        assert_eq!(t.install(&bad, true), Err(Failure::Corrupt));
        let mut cert = p.clone();
        cert.record.votes = [2, 2];
        cert.checksum = cert.digest().unwrap();
        assert_eq!(t.install(&cert, false), Err(Failure::Corrupt));
        assert_eq!(t.base().unwrap(), w.base);
        t.install(&p, false).unwrap();
        assert_eq!(t.install(&p, false), Err(Failure::Stale));
        p.source = 0;
        assert_eq!(t.install(&p, false), Err(Failure::Stale));
        assert_eq!(t.begin(&altered), Err(Failure::Stale));
        assert!(matches!(promote(d.each_mut(), t), Err(Failure::Unknown)));
        assert!(d.iter().all(Replica::healthy));
    });
}

#[test]
fn an_old_snapshot_cannot_authorize_the_live_tip() {
    fixture(|root, cfg, donors, mut t, old| {
        let mut d = fill(cfg, donors, 2, 2);
        let other = Window::pin(d.each_ref(), t.base().unwrap(), 0, CAP).unwrap();
        let wrong = d[1].export(&other, 1, true).unwrap();
        t.begin(&old).unwrap();
        assert_eq!(t.install(&wrong, true), Err(Failure::Stale));
        copy(&mut d, &mut t, &old);
        assert!(matches!(promote(d.each_mut(), t), Err(Failure::Unknown)));
        let mut t = Learner::open(&root.join("learner"), cfg).unwrap();
        let w = Window::pin(d.each_ref(), t.base().unwrap(), 0, CAP).unwrap();
        copy(&mut d, &mut t, &w);
        let (next, member) = promote(d.each_mut(), t).unwrap();
        assert_eq!(next.generation, 2);
        assert_eq!(member.state.head, w.through);
        assert_eq!(member.state.member, 0);
    });
}

#[test]
fn every_partial_barrier_recovers_only_the_bound_learner() {
    for stop in 1..=4 {
        fixture(|root, cfg, mut d, mut t, w| {
            copy(&mut d, &mut t, &w);
            let mut step = 0;
            let interrupted = switch::transition(d.each_mut(), t, || {
                step += 1;
                if step == stop {
                    Err(Failure::Unknown)
                } else {
                    Ok(())
                }
            });
            assert!(matches!(interrupted, Err(Failure::Unknown)));
            let generations = d.each_ref().map(|r| r.state.config);
            drop(d);
            let mut d = std::array::from_fn(|i| {
                Replica::open(
                    &root.join((i + 1).to_string()),
                    generations[i],
                    (i + 1) as u8,
                )
                .unwrap()
            });
            assert!(
                d[0].handle(Packet {
                    config: cfg,
                    member: 1,
                    term: 7,
                    call: Call::Promise
                })
                .fenced()
            );
            let target = root.join("learner");
            let mut t = Learner::open(&target, cfg).unwrap();
            let old = t.window.clone();
            t.window.as_mut().unwrap().term += 1;
            assert!(switch::transition(d.each_mut(), t, || Ok(())).is_err());
            let t = Learner::open(&target, cfg).unwrap();
            assert_eq!(t.window, old);
            let (next, member) = promote(d.each_mut(), t).unwrap();
            assert_eq!(next.generation, 2);
            assert_eq!(member.state.head, w.through);
            assert!(
                d.iter().all(
                    |r| r.state.config == next && r.state.enrollment == member.state.enrollment
                )
            );
            drop(member);
            assert!(Learner::open(&target, cfg).is_err());
            assert_eq!(
                Replica::open(&target, next, 0).unwrap().state.head,
                w.through
            );
        });
    }
}

#[test]
fn lost_projection_commit_recovers_from_one_installed_command() {
    fixture(|root, cfg, mut d, mut t, w| {
        use crate::backup::{self, BackupOptions};
        let target = root.join("learner");
        t.begin(&w).unwrap();
        let first = d[0].export(&w, 1, true).unwrap();
        t.install(&first, true).unwrap();
        drop(t);
        let view = target.join("view");
        let package = root.join("first");
        let opt = BackupOptions::default();
        backup::backup(&view, &package, opt).unwrap();
        let mut t = Learner::open(&target, cfg).unwrap();
        let second = d[0].export(&w, 2, true).unwrap();
        let head = t.install(&second, true).unwrap();
        drop(t);
        std::fs::remove_dir_all(&view).unwrap();
        backup::restore(&package, &view, opt).unwrap();
        let mut t = Learner::open(&target, cfg).unwrap();
        assert_eq!(t.base().unwrap().head, head);
        assert_eq!(t.snapshot().unwrap().work.replayed, 1);
        assert_eq!(t.install(&second, true), Err(Failure::Stale));
        let last = d[1].export(&w, 3, true).unwrap();
        t.install(&last, true).unwrap();
        let (_, r) = promote(d.each_mut(), t).unwrap();
        assert_eq!(r.state.head, w.through);
    })
}

#[test]
fn unresolved_ballot_blocks_the_switch_without_fencing_healthy_members() {
    fixture(|_, cfg, mut d, mut t, w| {
        copy(&mut d, &mut t, &w);
        let mut call = |op| {
            d[1].handle(Packet {
                config: cfg,
                term: 1,
                member: 2,
                call: op,
            })
            .value
            .unwrap()
        };
        let Value::Answer(Answer::View(base)) =
            call(Call::Read(w.through.clone(), 0, Read::View(0, None)))
        else {
            panic!("view")
        };
        let next = Command {
            actor: 0,
            request: Request {
                id: 99,
                base,
                action: Action::Policy(branches::Rule::Erase(2)),
            },
        };
        assert!(matches!(
            call(Call::Accept(w.through.clone(), next)),
            Value::Voted(_)
        ));
        assert!(matches!(promote(d.each_mut(), t), Err(Failure::Unknown)));
        assert!(
            d.iter()
                .all(|r| r.healthy() && r.state.enrollment.is_none())
        );
    })
}

#[test]
fn unrelated_owner_with_valid_epoch_is_not_a_recovered_volume() {
    fixture(|root, cfg, mut d, mut t, w| {
        copy(&mut d, &mut t, &w);
        drop(t);
        let path = root.join("learner");
        let b = path.join("data/b");
        std::fs::remove_dir_all(&b).unwrap();
        drop(crate::handoff::owner::Owner::create(&b).unwrap());
        assert!(matches!(Learner::open(&path, cfg), Err(Failure::Corrupt)));
    });
}
