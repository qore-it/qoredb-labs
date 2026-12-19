use super::super::super::super::tests::pin;
use super::super::super::tests::sealed;
use super::super::tests::{fixture_with, witness};
use super::*;
use std::{fs, sync::mpsc, thread, time::Duration};

const A: [Target; 2] = [(0, 0), (1, 3)];
const B: [Target; 2] = [(0, 1), (1, 2)];
const C: [Target; 2] = [(0, 4), (1, 0)];

mod admission;
mod readback;

impl PinSet<'_> {
    fn station(&self, dir: &Path, expected: &Selection, direct: bool) -> Result<(Station, Grant)> {
        self.open_station(dir, expected, Admission::Combined, direct)
    }
}

fn install(s: &Station, g: &Grant, pair: [Target; 2]) -> (Grant, Ticket) {
    let work = s.reserve(g, pair).unwrap();
    for i in 0..2 {
        work.prepare(i, |_| true).unwrap();
    }
    let result = work
        .publish(
            |_| true,
            |n| {
                assert!(s.lease(g).is_err());
                witness(&s.owner, n).unwrap();
            },
        )
        .unwrap();
    assert!(s.reserve(&result.0, C).is_err());
    result
}

#[test]
fn running_claim_and_queue_credits_survive_a_second_durable_cut() {
    let (root, digest, base) = fixture_with([0, 0]);
    let (s, g) = pin(&digest).station(root.path(), &base, false).unwrap();
    let (first, t) = install(&s, &g, A);
    let (held, wait) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    thread::scope(|scope| {
        let owner = &s;
        let ticket = &t;
        let worker = scope.spawn(move || {
            owner.reap(ticket, |p| {
                if p == Phase::Claimed {
                    held.send(()).unwrap();
                    resume.recv_timeout(Duration::from_secs(20)).unwrap();
                }
                true
            })
        });
        wait.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(s.reap(&t, |_| true), Err(Failure::Unavailable));
        assert!(s.reserve(&first, [A[0], C[1]]).is_err());
        let (second, u) = install(&s, &first, B);
        assert!(!worker.is_finished());
        assert_eq!(s.outstanding().unwrap(), 2);
        assert!(s.reserve(&second, C).is_err());
        assert_eq!(s.reap(&u, |_| true).unwrap(), 6);
        assert!(s.reserve(&second, C).is_ok());
        assert!(s.reserve(&second, A).is_err());
        assert_eq!(
            fs::read(root.path().join("ACTIVE")).unwrap(),
            base.advance(&A).unwrap().advance(&B).unwrap().page()
        );
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap().unwrap(), 4);
        assert_eq!(s.outstanding().unwrap(), 0);
        witness(&s.owner, &second).unwrap();
    });
}

#[test]
fn stale_cleanup_cannot_delete_the_reused_name_live_or_inactive() {
    let (root, digest, base) = fixture_with([0, 0]);
    let (s, g) = pin(&digest).station(root.path(), &base, false).unwrap();
    let (n, old) = install(&s, &g, A);
    let file = root.path().join("slots/0-0-0/0.pack");
    let bytes = fs::read(&file).unwrap();
    s.reap(&old, |_| true).unwrap();
    assert!(!file.exists());
    let (g, next) = install(&s, &n, A);
    assert_eq!(s.reap(&old, |_| true), Err(Failure::Stale));
    assert_eq!(fs::read(&file).unwrap(), bytes);
    witness(&s.owner, &g).unwrap();
    s.reap(&next, |_| true).unwrap();
    let (n, third) = install(&s, &g, A);
    assert_eq!(s.reap(&old, |_| true), Err(Failure::Stale));
    assert_eq!(fs::read(&file).unwrap(), bytes);
    s.reap(&third, |_| true).unwrap();
    assert!(!file.exists());
    witness(&s.owner, &n).unwrap();
}

#[test]
fn revocation_during_cleanup_blocks_the_next_unlink() {
    let (root, digest, base) = fixture_with([0, 0]);
    let (s, g) = pin(&digest).station(root.path(), &base, false).unwrap();
    let (n, t) = install(&s, &g, A);
    let mut rotated = None;
    let attempt = s.reap(&t, |p| {
        if p == Phase::Unlinked {
            rotated = Some(s.revoke(&n).unwrap());
        }
        true
    });
    assert_eq!(attempt, Err(Failure::Stale));
    let now = rotated.unwrap();
    assert!(s.lease(&n).is_err());
    witness(&s.owner, &now).unwrap();
    assert!(s.reserve(&now, B).is_err());
    assert!(s.recover(&now).is_err());
    drop(s);
    let (s, g) = pin(&digest)
        .station(root.path(), &base.advance(&A).unwrap(), false)
        .unwrap();
    assert_eq!(s.reap(&t, |_| true), Err(Failure::Stale));
    assert_eq!(s.recover(&g).unwrap(), 3);
    assert!(s.reserve(&g, B).is_ok());
}

#[test]
fn changed_file_or_slot_cannot_be_cleaned_by_an_old_ticket() {
    for kind in 0..3 {
        let (root, digest, base) = fixture_with([0, 0]);
        let (s, g) = pin(&digest).station(root.path(), &base, false).unwrap();
        let (n, t) = install(&s, &g, A);
        let dir = root.path().join("slots/0-0-0");
        let p = dir.join("0.pack");
        let bytes = fs::read(&p).unwrap();
        match kind {
            0 => {
                fs::remove_file(&p).unwrap();
                sealed(&p, &bytes);
            }
            1 => fs::hard_link(&p, root.path().join("alias")).unwrap(),
            _ => {
                fs::rename(&dir, root.path().join("away")).unwrap();
                fs::create_dir(&dir).unwrap();
                sealed(&p, &bytes);
            }
        }
        assert!(s.reap(&t, |_| true).is_err());
        assert_eq!(fs::read(&p).unwrap(), bytes);
        assert!(root.path().join("slots/1-3-0/3.pack").exists());
        if kind < 2 {
            witness(&s.owner, &n).unwrap();
        }
        assert!(s.reserve(&n, B).is_err());
    }
}

#[test]
fn interruption_with_existing_debt_requires_exact_recovery_and_no_old_grants() {
    for stop in [Edge::Draining, Edge::Published, Edge::Serving] {
        let (root, digest, base) = fixture_with([0, 0]);
        let set = pin(&digest);
        let (s, g) = set.station(root.path(), &base, false).unwrap();
        let (n, t) = install(&s, &g, A);
        let old = base.advance(&A).unwrap();
        let next = old.advance(&B).unwrap();
        let w = s.reserve(&n, B).unwrap();
        for i in 0..2 {
            w.prepare(i, |_| true).unwrap();
        }
        assert!(w.publish(|e| e != stop, |_| {}).is_err());
        drop(w);
        drop(s);
        let (selected, wrong) = if stop == Edge::Draining {
            (&old, &next)
        } else {
            (&next, &old)
        };
        assert!(set.station(root.path(), wrong, false).is_err());
        assert!(
            set.open_bounded(root.path(), selected, true, false, 2)
                .is_err()
        );
        let (s, g) = set.station(root.path(), selected, false).unwrap();
        assert!(s.reserve(&g, C).is_err());
        assert!(s.reap(&t, |_| true).is_err());
        assert_eq!(s.recover(&g).unwrap(), 10);
        assert_eq!(s.recover(&g).unwrap(), 0);
        assert!(s.lease(&n).is_err());
        witness(&s.owner, &g).unwrap();
    }
}
