use super::*;

const D: [Target; 2] = [(0, 2), (1, 4)];

fn full(
    set: &PinSet<'_>,
    path: &Path,
    base: &Selection,
    mode: Admission,
) -> (Station, Grant, Ticket, Ticket) {
    let (s, g) = set.open_station(path, base, mode, false).unwrap();
    let (a, first) = install(&s, &g, A);
    let (b, second) = install(&s, &a, B);
    assert_eq!(s.outstanding().unwrap(), 2);
    assert!(s.reserve(&b, [A[0], C[1]]).is_err());
    (s, b, first, second)
}

fn prepare<'a>(s: &'a Station, g: &Grant) -> (Work<'a>, [[u64; 2]; 2]) {
    let w = s.reserve(g, C).unwrap();
    let ids = [0, 1].map(|j| w.prepare(j, |_| true).unwrap().staged);
    assert!(s.reserve(g, D).is_err());
    (w, ids)
}

#[test]
fn same_three_slots_distinguish_preparing_from_publishing() {
    for mode in [Admission::Combined, Admission::Split, Admission::Pool] {
        let (root, digest, base) = fixture_with([0, 0]);
        let path = root.path();
        let set = pin(&digest);
        let (s, g, a, b) = full(&set, path, &base, mode);
        if mode == Admission::Combined {
            assert!(s.reserve(&g, C).is_err());
            assert!(
                fs::read_dir(path.join("slots/0-4-1"))
                    .unwrap()
                    .next()
                    .is_none()
            );
            continue;
        }
        let (w, ids) = prepare(&s, &g);
        let selected = base.advance(&A).unwrap().advance(&B).unwrap();
        if mode == Admission::Split {
            for _ in 0..2 {
                assert!(matches!(
                    w.publish(|_| panic!("staged without capacity"), |_| panic!()),
                    Err(Failure::Unavailable)
                ));
                assert!(!path.join("NEXT").exists());
                assert_eq!(fs::read(path.join("ACTIVE")).unwrap(), selected.page());
                witness(&s.owner, &g).unwrap();
            }
            assert_eq!(s.reap(&b, |_| true), Ok(6));
        }
        let (next, c) = w.publish(|_| true, |_| {}).unwrap();
        drop(w);
        assert_eq!(c.charge().depth, mode.claims());
        assert_eq!(
            fs::read(path.join("ACTIVE")).unwrap(),
            selected.advance(&C).unwrap().page()
        );
        assert_eq!(C.map(|(i, r)| s.identity(&next, i, r).unwrap()), ids);
        assert!(s.reserve(&next, A).is_err());
        if mode == Admission::Pool {
            assert!(s.reserve(&next, D).is_err());
            assert_eq!(s.reap(&b, |_| true), Ok(6));
        }
        assert_eq!(s.reap(&c, |_| true), Ok(4));
        assert!(s.reserve(&next, D).is_ok());
        assert!(s.reserve(&next, A).is_err());
        assert_eq!(s.reap(&a, |_| true), Ok(4));
        assert_eq!(s.outstanding().unwrap(), 0);
        witness(&s.owner, &next).unwrap();
    }
}

#[test]
fn split_credit_wait_keeps_the_original_standby_proof() {
    let (root, digest, base) = fixture_with([0, 0]);
    let (s, g, _, b) = full(&pin(&digest), root.path(), &base, Admission::Split);
    let (w, _) = prepare(&s, &g);
    assert!(w.publish(|_| true, |_| {}).is_err());
    let p = root.path().join("slots/0-4-1/4.pack");
    let bytes = fs::read(&p).unwrap();
    fs::remove_file(&p).unwrap();
    sealed(&p, &bytes);
    s.reap(&b, |_| true).unwrap();
    assert!(matches!(
        w.publish(|_| panic!(), |_| panic!()),
        Err(Failure::Stale)
    ));
    assert!(!root.path().join("NEXT").exists());
    witness(&s.owner, &g).unwrap();
}

#[test]
fn a_failed_worker_cannot_lend_its_credit_to_waiting_work() {
    for mode in [Admission::Split, Admission::Pool] {
        let (root, digest, base) = fixture_with([0, 0]);
        let set = pin(&digest);
        let (s, g, a, b) = full(&set, root.path(), &base, mode);
        let (w, _) = prepare(&s, &g);
        assert_eq!(
            s.reap(&a, |p| p != Phase::Unlinked),
            Err(Failure::Unavailable)
        );
        assert_eq!(s.reap(&b, |_| true), Ok(6));
        assert!(matches!(
            w.publish(|_| panic!(), |_| panic!()),
            Err(Failure::Unavailable)
        ));
        drop(w);
        assert!(s.reserve(&g, D).is_err());
        assert!(s.recover(&g).is_err());
        drop(s);
        let selected = base.advance(&A).unwrap().advance(&B).unwrap();
        let (s, g) = set
            .open_station(root.path(), &selected, mode, false)
            .unwrap();
        assert_eq!(s.recover(&g), Ok(7));
        assert!(s.reserve(&g, C).is_ok());
    }
}

#[test]
fn six_inactive_roles_require_the_declared_restart_bound() {
    for mode in [Admission::Split, Admission::Pool] {
        let (root, digest, base) = fixture_with([0, 0]);
        let set = pin(&digest);
        let (s, g, t, _) = full(&set, root.path(), &base, mode);
        let (w, _) = prepare(&s, &g);
        let before = base.advance(&A).unwrap().advance(&B).unwrap();
        let after = before.advance(&C).unwrap();
        let (cut, wrong) = if mode == Admission::Split {
            assert!(w.publish(|_| true, |_| {}).is_err());
            (&before, &after)
        } else {
            assert!(w.publish(|p| p != Edge::Published, |_| {}).is_err());
            (&after, &before)
        };
        drop(w);
        drop(s);
        assert!(set.station(root.path(), cut, false).is_err());
        assert!(set.open_station(root.path(), wrong, mode, false).is_err());
        let (s, g) = set.open_station(root.path(), cut, mode, false).unwrap();
        assert_eq!(s.reap(&t, |_| true), Err(Failure::Stale));
        assert!(s.reserve(&g, D).is_err());
        assert_eq!(s.recover(&g), Ok(14));
        assert_eq!(s.recover(&g), Ok(0));
        witness(&s.owner, &g).unwrap();
    }
}
