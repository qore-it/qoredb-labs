use super::*;
use branches::{Action, Edit, Rule, Write};
use std::sync::Mutex;

struct Voters([Mutex<Replica>; 3]);
impl Network for &Voters {
    fn send(&self, member: u8, packet: &Packet) -> Option<Response> {
        Some(
            self.0[member as usize]
                .lock()
                .unwrap()
                .handle(packet.clone()),
        )
    }
}

fn cluster(path: &Path, mode: Publication) -> (Voters, Config) {
    let cfg = live::bootstrap(path, [4, 5, 6]).unwrap();
    let peers = std::array::from_fn(|i| {
        let mut r = Replica::open(&path.join(i.to_string()), cfg, i as u8).unwrap();
        r.use_publication(mode).unwrap();
        Mutex::new(r)
    });
    (Voters(peers), cfg)
}

fn batch(l: &mut Leader<&Voters>) -> (Vec<Transaction>, Batch) {
    let mut intents = vec![];
    for i in 1..=4 {
        let mut t = l.begin(0, 0, i).unwrap();
        if i == 2 {
            assert!(
                l.range(&mut t, 1, 3, Select::Latest)
                    .unwrap()
                    .items
                    .is_empty()
            );
        }
        let text = format!("position {i}");
        t.put(1, if i == 4 { 5 } else { 30 }, &text).unwrap();
        t.put(130, i as i64, &text).unwrap();
        intents.push(t);
    }
    let b = l.certify(Mode::Ordered, &intents).unwrap();
    assert_eq!(
        b.outcomes.iter().map(|r| r.verdict).collect::<Vec<_>>(),
        [
            Verdict::Committed,
            Verdict::Conflict,
            Verdict::Committed,
            Verdict::Committed
        ]
    );
    (intents, b)
}

fn view(l: &Leader<&Voters>, through: u64) -> View {
    let Answer::View(v) = l.read(0, Read::At(0, through)).unwrap() else {
        panic!("pin")
    };
    assert_eq!(v.cut.through, through);
    v
}

fn audit(l: &Leader<&Voters>) -> Vec<View> {
    let mut views = vec![];
    for (i, expected) in [0, 1, 1, 3, 4].into_iter().enumerate() {
        let v = view(l, i as u64);
        for key in [1, 130] {
            let Answer::Point(p) = l
                .read(0, Read::Point(v.clone(), key, Select::Latest))
                .unwrap()
            else {
                panic!("lookup")
            };
            assert_eq!(
                p.document.as_ref().map(|d| d.id.transaction).unwrap_or(0),
                expected
            );
            assert_eq!(
                p.document.and_then(|d| d.previous).map(|p| p.transaction),
                match expected {
                    4 => Some(3),
                    3 => Some(1),
                    _ => None,
                }
            );
        }
        views.push(v);
    }
    for (bound, want) in [(4, None), (5, Some(4)), (30, Some(3))] {
        let Answer::Point(p) = l
            .read(
                0,
                Read::Point(views[4].clone(), 1, Select::Effective(bound)),
            )
            .unwrap()
        else {
            panic!("time")
        };
        assert_eq!(p.document.map(|doc| doc.id.transaction), want);
    }
    assert_eq!(
        l.read(0, Read::At(0, 5)),
        Err(Failure::Rejected(branches::Error::Stale))
    );
    views
}

#[test]
fn each_position_survives_the_shared_physical_transaction() {
    for mode in [
        Publication::Pipeline,
        Publication::Grouped,
        Publication::Suffix,
    ] {
        let temp = tempfile::tempdir().unwrap();
        let (net, cfg) = cluster(&temp.path().join("peers"), mode);
        let mut l = Leader::elect(cfg, 1, &net).unwrap();
        let (requests, b) = batch(&mut l);
        let views = audit(&l);
        for peer in &net.0 {
            let mut r = peer.lock().unwrap();
            let status = r.projection().unwrap();
            assert_eq!(status.debt, if mode == Publication::Suffix { 4 } else { 0 });
            r.flush_projection().unwrap();
            let done = r.projection().unwrap();
            assert_eq!(done.durable, 4);
            assert_eq!(done.debt, 0);
            assert_eq!(
                done.work.catalog_commits,
                if mode == Publication::Pipeline { 4 } else { 1 }
            );
            assert_eq!(done.work.owner_commits, 2);
        }
        assert_eq!(audit(&l), views);
        assert_eq!(
            l.certify(Mode::Serial, &requests).unwrap().outcomes,
            b.outcomes
        );
    }
}

#[test]
fn failed_owner_barrier_or_prefix_flush_forces_reopen_and_exact_replay() {
    for (mode, index, replay) in [(Publication::Grouped, 3, 4), (Publication::Pipeline, 2, 2)] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("nodes");
        let (net, cfg) = cluster(&path, Publication::Suffix);
        let mut l = Leader::elect(cfg, 1, &net).unwrap();
        let (tx, b) = batch(&mut l);
        let pins = audit(&l);
        for peer in &net.0 {
            let mut r = peer.lock().unwrap();
            r.publication = Some(mode);
            let failed = r.flush_with(|i| {
                if i == index {
                    Err(crate::Error::Invalid("interrupted"))
                } else {
                    Ok(())
                }
            });
            assert!(failed.is_err());
            assert!(r.failed);
            assert_eq!(r.flush_projection(), Err(Failure::Unavailable));
        }
        assert_eq!(l.read(0, Read::View(0, None)), Err(Failure::NoQuorum));
        drop(net);
        let reopened = Voters(std::array::from_fn(|i| {
            let r = Replica::open(&path.join(i.to_string()), cfg, i as u8).unwrap();
            assert_eq!(r.work.replayed, replay);
            Mutex::new(r)
        }));
        let mut successor = Leader::elect(cfg, 2, &reopened).unwrap();
        assert_eq!(audit(&successor), pins);
        assert_eq!(
            successor.certify(Mode::Ordered, &tx).unwrap().outcomes,
            b.outcomes
        );
    }
}

#[test]
fn stalled_suffix_serves_exact_retries_but_refuses_new_debt_before_voting() {
    let temp = tempfile::tempdir().unwrap();
    let (net, cfg) = cluster(&temp.path().join("peers"), Publication::Suffix);
    let mut l = Leader::elect(cfg, 1, &net).unwrap();
    let (requests, b) = batch(&mut l);
    let old = view(&l, 1);
    let mut next = l.begin(0, 0, 5).unwrap();
    next.put(2, 1, "new").unwrap();
    assert_eq!(
        l.certify(Mode::Ordered, &requests).unwrap().outcomes,
        b.outcomes
    );
    assert_eq!(
        l.certify(Mode::Ordered, std::slice::from_ref(&next)),
        Err(Failure::Limit)
    );
    let fork = Command {
        actor: 0,
        request: Request {
            id: 6,
            base: old.clone(),
            action: Action::Fork { child: 1, owner: 1 },
        },
    };
    assert_eq!(l.commit(&fork), Err(Failure::Limit));
    for peer in &net.0 {
        let mut r = peer.lock().unwrap();
        assert_eq!(r.work.votes, 4);
        assert!(r.state.accepted.is_none());
        assert_eq!(r.defer_install(false), Err(Failure::Invalid));
        r.flush_projection().unwrap();
        r.defer_install(false).unwrap();
        assert_eq!(r.projection().unwrap().mode, Publication::Grouped);
        r.defer_install(true).unwrap();
    }
    l.certify(Mode::Ordered, &[next]).unwrap();
    l.commit(&fork).unwrap();
    let Answer::View(child) = l.read(1, Read::View(1, None)).unwrap() else {
        panic!()
    };
    let Answer::Point(p) = l.read(1, Read::Point(child, 1, Select::Latest)).unwrap() else {
        panic!()
    };
    assert_eq!(p.document.unwrap().edit, Edit::Put("position 1".into()));
    let revoke = Command {
        actor: 0,
        request: Request {
            id: 7,
            base: view(&l, 6),
            action: Action::Policy(Rule::Erase(1)),
        },
    };
    l.commit(&revoke).unwrap();
    assert!(matches!(
        l.read(0, Read::Point(old, 1, Select::Latest)),
        Err(Failure::Rejected(branches::Error::Stale))
    ));
    let Answer::Point(p) = l
        .read(0, Read::Point(view(&l, 1), 1, Select::Latest))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(p.document.unwrap().edit, Edit::Erased);
}

#[test]
fn a_lost_overlay_replays_policy_before_serving_older_cuts() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("nodes");
    let (net, cfg) = cluster(&path, Publication::Suffix);
    let mut l = Leader::elect(cfg, 1, &net).unwrap();
    let cmd = Command {
        actor: 0,
        request: Request {
            id: 1,
            base: view(&l, 0),
            action: Action::Update(vec![Write {
                key: 1,
                time: 5,
                edit: Edit::Put("restricted".into()),
            }]),
        },
    };
    l.commit(&cmd).unwrap();
    let raw = view(&l, 1);
    l.commit(&Command {
        actor: 0,
        request: Request {
            id: 2,
            base: raw.clone(),
            action: Action::Policy(Rule::Erase(1)),
        },
    })
    .unwrap();
    drop(net);
    let mut r = Replica::open(&path.join("1"), cfg, 1).unwrap();
    assert_eq!(r.snapshot().unwrap().work.replayed, 2);
    assert_eq!(
        r.view.point(0, &raw, 1, Select::Latest),
        Err(branches::Error::Stale)
    );
    let relabelled = r.view.position(0, 0, 1).unwrap();
    assert_eq!(relabelled.policy, 2);
    assert_eq!(
        r.view
            .point(0, &relabelled, 1, Select::Latest)
            .unwrap()
            .document
            .unwrap()
            .edit,
        Edit::Erased
    );
}

#[test]
fn a_failed_install_seals_the_held_run_before_staging_the_catalog() {
    for (policy, layout) in [
        (Closure::Carry, live::Layout::Inline),
        (Closure::Frontier, live::Layout::Protected),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("peers");
        let cfg = live::bootstrap_with(&path, [4, 5, 6], layout).unwrap();
        let reopen = || {
            Voters(std::array::from_fn(|i| {
                let mut r = Replica::open(&path.join(i.to_string()), cfg, i as u8).unwrap();
                r.use_closure(policy).unwrap();
                Mutex::new(r)
            }))
        };
        let net = reopen();
        let mut l = Leader::elect(cfg, 1, &net).unwrap();
        let (tx, expected) = batch(&mut l);
        let pins = audit(&l);
        for peer in &net.0 {
            let mut r = peer.lock().unwrap();
            assert_eq!(r.closure().unwrap().debt, 4);
            let before: Status = load(&r.ledger, STATUS).unwrap();
            assert_eq!(before.head.slot, 0);
            assert_eq!(before.accepted.unwrap().next, *l.head());
            assert!(
                r.flush_with(|_| Err(crate::Error::Invalid("interrupted")))
                    .is_err()
            );
            assert!(matches!(r.closure(), Err(Failure::Unavailable)));
            let after: Status = load(&r.ledger, STATUS).unwrap();
            assert_eq!(after.head, *l.head());
            assert_eq!(after.accepted, None);
        }
        assert_eq!(l.read(0, Read::At(0, 1)), Err(Failure::NoQuorum));
        drop(net);
        let net = reopen();
        for peer in &net.0 {
            let r = peer.lock().unwrap();
            assert_eq!(r.work.replayed, 4);
            assert_eq!(r.projection().unwrap().debt, 0);
            assert_eq!(r.closure().unwrap().debt, 0);
        }
        let mut leader = Leader::elect(cfg, 2, &net).unwrap();
        assert_eq!(audit(&leader), pins);
        let retry = leader.certify(Mode::Ordered, &tx).unwrap();
        assert_eq!(retry.reused, [true; 4]);
        assert_eq!(retry.outcomes, expected.outcomes);
    }
}

#[test]
fn independent_batches_without_an_acceptance_do_not_vote_on_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("peers");
    let cfg = live::bootstrap_with(&path, [4, 5, 6], live::Layout::Protected).unwrap();
    let reopen = || {
        Voters(std::array::from_fn(|i| {
            let mut r = Replica::open(&path.join(i.to_string()), cfg, i as u8).unwrap();
            r.use_closure(Closure::Frontier).unwrap();
            Mutex::new(r)
        }))
    };
    let net = reopen();
    let l = Leader::elect(cfg, 1, &net).unwrap();
    let cmd = Command {
        actor: 0,
        request: Request {
            id: 1,
            base: view(&l, 0),
            action: Action::Update(vec![Write {
                key: 1,
                time: 5,
                edit: Edit::Put("unaccepted".into()),
            }]),
        },
    };
    let next = l.head().advance(&cmd).unwrap();
    for peer in &net.0 {
        let mut r = peer.lock().unwrap();
        let vote = Stored::Complete {
            prior: l.head().clone(),
            command: cmd.clone(),
        };
        let mut entries = vec![row(format!("vote/{}", next.digest), &vote).unwrap()];
        assert!(r.protected.as_mut().unwrap().stage(&mut entries).unwrap());
    }
    drop(net);
    let net = reopen();
    let mut l = Leader::elect(cfg, 2, &net).unwrap();
    assert_eq!(l.head().slot, 0);
    assert_eq!(l.commit(&cmd).unwrap().sequence, 1);
    for peer in &net.0 {
        let r = peer.lock().unwrap();
        assert_eq!(r.closure().unwrap().work.body_writes, 0);
        assert_eq!(r.work.votes, 1);
    }
}
