use super::*;
use pair::ReadLease::{Held, Pinned};

#[test]
fn singleton_failure_blocks_the_staged_peer_even_with_room() {
    let (dir, digest, base) = fixture_with([0, 0]);
    let set = pin(&digest);
    for mode in [Admission::Combined, Admission::Split] {
        let (s, g) = set.open_station(dir.path(), &base, mode, false).unwrap();
        assert!(matches!(s.reserve_subsets(&g, B), Err(Failure::Invalid)));
    }
    let (s, g) = set
        .open_station(dir.path(), &base, Admission::Pool, false)
        .unwrap();
    let w = s.reserve_subsets(&g, B).unwrap();
    w.prepare(1, Pinned, |_| true).unwrap();
    w.prepare(0, Pinned, |_| true).unwrap();
    let (n, t) = w.select(1, |_| true, |_| {}).unwrap();
    assert_eq!(t.charge().depth, 1);
    assert_eq!(
        s.reap(&t, |e| e != Phase::Unlinked),
        Err(Failure::Unavailable)
    );
    assert!(matches!(
        w.select(0, |_| panic!(), |_| panic!()),
        Err(Failure::Unavailable)
    ));
    drop(w);
    assert_eq!(s.outstanding(), Ok(1));
    assert!(s.reserve_subsets(&n, C).is_err());
    witness(&s.owner, &n).unwrap();
    drop(s);
    let after = base.advance(&B[1..]).unwrap();
    let (s, g) = set
        .open_station(dir.path(), &after, Admission::Pool, false)
        .unwrap();
    assert_eq!(s.reap(&t, |_| true), Err(Failure::Stale));
    assert_eq!(s.recover(&g), Ok(5));
    assert!(s.reserve_subsets(&g, B).is_ok());
}

#[test]
fn pin_does_not_exclude_a_peer_cut_or_authorize_early_use() {
    for policy in [Held, Pinned] {
        let (dir, digest, base) = fixture_with([0, 0]);
        let (s, g) = pin(&digest)
            .open_station(dir.path(), &base, Admission::Pool, false)
            .unwrap();
        let work = s.reserve_subsets(&g, A).unwrap();
        let first = work.prepare(0, policy, |_| true).unwrap();
        let (sent, wait) = mpsc::channel();
        let (go, resume) = mpsc::channel();
        let (intermediate, t, second) = thread::scope(|scope| {
            let w = &work;
            let reading = scope.spawn(move || {
                w.prepare(1, policy, |p| {
                    if p == Edge::Reading {
                        sent.send(()).unwrap();
                        resume.recv_timeout(Duration::from_secs(20)).unwrap();
                    }
                    true
                })
            });
            wait.recv_timeout(Duration::from_secs(20)).unwrap();
            assert_eq!(s.owner.live.try_write().is_ok(), policy == Pinned);
            assert!(matches!(
                work.select(1, |_| panic!(), |_| panic!()),
                Err(Failure::Unavailable)
            ));
            let (n, t) = work
                .select(
                    0,
                    |p| {
                        if p == Edge::Draining && policy == Held {
                            go.send(()).unwrap();
                        }
                        true
                    },
                    |fresh| {
                        witness(&s.owner, fresh).unwrap();
                        assert!(s.lease(&g).is_err());
                    },
                )
                .unwrap();
            assert_eq!(s.identity(&n, 0, 0).unwrap(), first.staged);
            assert_eq!(
                fs::read(dir.path().join("ACTIVE")).unwrap(),
                base.advance(&A[..1]).unwrap().page()
            );
            if policy == Pinned {
                assert!(!reading.is_finished());
                go.send(()).unwrap();
            }
            (n, t, reading.join().unwrap().unwrap())
        });
        let (next, u) = work.select(1, |_| true, |_| {}).unwrap();
        assert_eq!(s.identity(&next, 1, 3).unwrap(), second.staged);
        assert!(s.lease(&intermediate).is_err());
        drop(work);
        assert_eq!(s.outstanding(), Ok(2));
        assert!(s.reserve_subsets(&next, B).is_err());
        assert_eq!(s.reap(&u, |_| true), Ok(1));
        assert!(s.reserve_subsets(&next, B).is_ok());
        assert!(s.reserve(&next, A).is_err());
        assert_eq!(s.reap(&t, |_| true), Ok(3));
        assert_eq!(s.reap(&t, |_| true), Err(Failure::Stale));
        witness(&s.owner, &next).unwrap();
    }
}

#[test]
fn revoked_grant_cannot_publish_a_locally_valid_readback() {
    let (dir, digest, base) = fixture_with([0, 0]);
    let (s, g) = pin(&digest)
        .open_bounded(dir.path(), &base, true, false, 2)
        .unwrap();
    let pair = s.reserve(&g, B).unwrap();
    let mut fresh = None;
    pair.prepare_with(0, Pinned, |p| {
        if p == Edge::Reading {
            fresh = Some(s.rotate(&g).unwrap());
        }
        true
    })
    .unwrap();
    assert!(matches!(
        pair.select(1, |_| panic!(), |_| panic!()),
        Err(Failure::Stale)
    ));
    assert!(!dir.path().join("NEXT").exists());
    drop(pair);
    let g = fresh.unwrap();
    assert_eq!(s.collect(&g), Ok(3));
    witness(&s, &g).unwrap();
}

#[test]
fn even_a_non_donor_change_on_the_same_volume_invalidates_the_pin() {
    let (dir, digest, base) = fixture_with([0, 0]);
    let (s, g) = pin(&digest)
        .open_bounded(dir.path(), &base, true, false, 2)
        .unwrap();
    let pair = s.reserve(&g, [(0, 4), (0, 1)]).unwrap();
    pair.prepare(0, |_| true).unwrap();
    let mut current = None;
    let result = pair.prepare_with(1, Pinned, |p| {
        if p == Edge::Reading {
            current = Some(pair.select(1, |_| true, |_| {}).unwrap().0);
        }
        true
    });
    assert!(matches!(result, Err(Failure::Stale)));
    assert!(pair.select(2, |_| panic!(), |_| panic!()).is_err());
    drop(pair);
    let n = current.unwrap();
    assert_eq!(s.collect(&n), Ok(3));
    witness(&s, &n).unwrap();
}

#[test]
fn failed_readback_cannot_be_resumed_by_replacing_the_staged_name() {
    let (dir, digest, base) = fixture_with([0, 0]);
    let (s, g) = pin(&digest)
        .open_station(dir.path(), &base, Admission::Pool, false)
        .unwrap();
    let w = s.reserve_subsets(&g, C).unwrap();
    let path = dir.path().join("slots/1-0-1/0.keys");
    let result = w.prepare(1, Pinned, |p| {
        if p == Edge::Reading {
            let bytes = fs::read(&path).unwrap();
            fs::remove_file(&path).unwrap();
            sealed(&path, &bytes);
        }
        true
    });
    assert!(result.is_err());
    assert!(w.prepare(1, Pinned, |_| true).is_err());
    assert!(w.select(1, |_| panic!(), |_| panic!()).is_err());
    drop(w);
    assert_eq!(s.recover(&g), Ok(3));
    witness(&s.owner, &g).unwrap();
}

#[test]
fn peer_cut_interruption_keeps_the_two_recovery_obligations() {
    for stop in [Edge::Staged, Edge::Published, Edge::Serving] {
        let (dir, digest, base) = fixture_with([0, 0]);
        let set = pin(&digest);
        let (s, g) = set
            .open_station(dir.path(), &base, Admission::Pool, false)
            .unwrap();
        let work = s.reserve_subsets(&g, B).unwrap();
        work.prepare(0, Pinned, |_| true).unwrap();
        work.prepare(1, Pinned, |p| {
            if p == Edge::Reading {
                assert!(work.select(0, |e| e != stop, |_| panic!()).is_err());
            }
            true
        })
        .unwrap();
        drop(work);
        drop(s);
        let after = base.advance(&B[..1]).unwrap();
        let (cut, wrong) = if stop == Edge::Staged {
            (&base, &after)
        } else {
            (&after, &base)
        };
        assert!(set.station(dir.path(), wrong, false).is_err());
        let (s, g) = set
            .open_station(dir.path(), cut, Admission::Pool, false)
            .unwrap();
        assert_eq!(s.recover(&g), Ok(6));
        assert_eq!(s.recover(&g), Ok(0));
        witness(&s.owner, &g).unwrap();
    }
}
