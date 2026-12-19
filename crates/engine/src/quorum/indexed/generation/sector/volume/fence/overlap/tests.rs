use super::super::super::tests::pin;
use super::super::tests::{files, sealed};
use super::*;
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    sync::mpsc,
    thread,
};

mod pair;

fn fixture() -> (tempfile::TempDir, String, Selection) {
    fixture_with([3, 12])
}

pub(super) fn fixture_with(masks: [u8; 2]) -> (tempfile::TempDir, String, Selection) {
    let (dir, digest) = files();
    let selected = pin(&digest).first(&masks).unwrap();
    let slots = dir.path().join("slots");
    let mut private = fs::DirBuilder::new();
    private.mode(0o700).create(&slots).unwrap();
    for (i, &mask) in selected.masks.iter().enumerate() {
        for r in 0..5 {
            for b in 0..2 {
                let d = slots.join(format!("{i}-{r}-{b}"));
                private.create(&d).unwrap();
                if b != 0 || mask & (1 << r) != 0 {
                    continue;
                }
                for ext in ["pack", "keys", "root"] {
                    if r >= 3 && ext != "pack" {
                        continue;
                    }
                    let name = format!("{r}.{ext}");
                    fs::rename(dir.path().join(i.to_string()).join(&name), d.join(name)).unwrap();
                }
            }
        }
    }
    sealed(&dir.path().join("ACTIVE"), &selected.page());
    (dir, digest, selected)
}

#[test]
fn writable_slot_roots_and_banks_are_not_trusted() {
    let (root, digest, expected) = fixture();
    let set = pin(&digest);
    for name in ["slots", "slots/0-0-0"] {
        let path = root.path().join(name);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o700
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o720)).unwrap();
        assert!(matches!(
            set.open_exchange(root.path(), &expected, true, false),
            Err(Failure::Corrupt)
        ));
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let (s, g) = set
        .open_exchange(root.path(), &expected, true, false)
        .unwrap();
    witness(&s, &g).unwrap();
}

pub(super) fn witness(s: &Exchange, g: &Grant) -> Result<()> {
    let reader = s.lease(g)?;
    assert!(
        reader
            .point(99, 1, Select::Latest, Access::Sector)?
            .selection
            .document
            .is_none()
    );
    let hit = reader
        .point(0, 1537, Select::Latest, Access::Sector)?
        .selection
        .document
        .unwrap();
    assert_eq!(hit.previous.unwrap().transaction, 1513);
    Ok(())
}

#[test]
fn all_roles_rejoin_and_a_returned_filename_does_not_restore_a_grant() {
    for policy in [Schedule::Early, Schedule::Late] {
        let (root, digest, mut expected) = fixture();
        let set = pin(&digest);
        let (s, mut g) = set
            .open_exchange(root.path(), &expected, true, false)
            .unwrap();
        let first = g.clone();
        for (i, r) in [(0, 1), (1, 2), (0, 0), (1, 3), (0, 4), (1, 0), (1, 0)] {
            let (fresh, bill) = s
                .repair(&g, i, r, policy, |phase| {
                    if phase == Edge::Reading {
                        assert_eq!(witness(&s, &g).is_ok(), policy == Schedule::Early);
                    }
                    true
                })
                .unwrap();
            assert_eq!(s.identity(&fresh, i, r).unwrap(), bill.staged);
            assert!(witness(&s, &g).is_err());
            assert!(witness(&s, &first).is_err());
            assert!(witness(&s, &fresh).is_ok());
            assert_eq!(s.collect(&fresh).unwrap(), 0);
            assert!(
                set.open_exchange(root.path(), &expected, true, false)
                    .is_err()
            );
            expected = expected.next(i, r).unwrap();
            g = fresh;
        }
        assert_eq!(expected.masks, [0, 0]);
        drop(s);
        let (s, n) = set
            .open_exchange(root.path(), &expected, false, false)
            .unwrap();
        assert!(witness(&s, &g).is_err());
        witness(&s, &n).unwrap();
    }
}

#[test]
fn a_fresh_grant_is_usable_while_the_old_slot_is_still_present() {
    let (dir, digest, selected) = fixture();
    let (s, g) = pin(&digest)
        .open_exchange(dir.path(), &selected, true, false)
        .unwrap();
    let (g, _) = s.repair(&g, 1, 2, Schedule::Early, |_| true).unwrap();
    let old = dir.path().join("slots/1-0-0/0.pack");
    let mut issued = None;
    let (next, bill) = s
        .publish(
            &g,
            1,
            0,
            Schedule::Early,
            |_| true,
            |fresh| {
                assert!(old.is_file());
                assert!(s.lease(&g).is_err());
                thread::scope(|t| t.spawn(|| witness(&s, fresh)).join().unwrap().unwrap());
                assert!(s.collect(fresh).is_err());
                issued = Some(fresh.clone());
            },
        )
        .unwrap();
    assert_eq!(bill.retired, 3);
    assert!(!old.exists());
    witness(&s, &issued.unwrap()).unwrap();
    witness(&s, &next).unwrap();
}

#[test]
fn pinned_reader_finishes_while_new_entries_and_another_writer_are_refused() {
    let (root, digest, expected) = fixture();
    let (s, g) = pin(&digest)
        .open_exchange(root.path(), &expected, true, false)
        .unwrap();
    let reader = s.lease(&g).unwrap();
    let (tx, rx) = mpsc::channel();
    thread::scope(|scope| {
        let writer = scope.spawn(|| {
            s.repair(&g, 0, 1, Schedule::Early, |e| {
                if e == Edge::Draining {
                    tx.send(()).unwrap();
                }
                true
            })
        });
        rx.recv_timeout(std::time::Duration::from_secs(15)).unwrap();
        assert!(s.lease(&g).is_err());
        assert!(s.repair(&g, 0, 1, Schedule::Early, |_| true).is_err());
        assert!(s.collect(&g).is_err());
        assert!(
            reader
                .point(99, 1, Select::Latest, Access::Page)
                .unwrap()
                .selection
                .document
                .is_none()
        );
        assert!(!writer.is_finished());
        drop(reader);
        let (n, _) = writer.join().unwrap().unwrap();
        assert!(s.lease(&g).is_err());
        witness(&s, &n).unwrap();
    });
}

fn touch(path: &Path) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o400)).unwrap();
}

#[test]
fn a_failed_standby_neither_invalidates_the_old_view_nor_accumulates() {
    let (root, digest, expected) = fixture();
    let (s, g) = pin(&digest)
        .open_exchange(root.path(), &expected, false, false)
        .unwrap();
    for (edge, name) in [
        (Edge::Reading, "1.pack"),
        (Edge::Checked, "1.keys"),
        (Edge::Locked, "1.root"),
    ] {
        let target = root.path().join("slots/0-1-1").join(name);
        assert!(
            s.repair(&g, 0, 1, Schedule::Early, |e| {
                if e == edge {
                    touch(&target);
                }
                true
            })
            .is_err()
        );
        witness(&s, &g).unwrap();
        assert!(s.repair(&g, 1, 2, Schedule::Early, |_| true).is_err());
        assert_eq!(s.collect(&g).unwrap(), 3);
        assert!(!target.exists());
    }
    assert!(
        s.repair(&g, 0, 1, Schedule::Early, |e| {
            if e == Edge::Reading {
                touch(&root.path().join("slots/1-0-0/0.keys"));
            }
            true
        })
        .is_err()
    );
    assert!(s.lease(&g).is_err());
}

#[test]
fn interrupted_publication_requires_exact_marker_and_bounded_garbage() {
    for edge in [Edge::Staged, Edge::Draining, Edge::Published, Edge::Serving] {
        let (root, digest, base) = fixture();
        let set = pin(&digest);
        let (s, g) = set.open_exchange(root.path(), &base, true, false).unwrap();
        let (g, _) = s.repair(&g, 1, 2, Schedule::Early, |_| true).unwrap();
        let old = base.next(1, 2).unwrap();
        let after = old.next(1, 4).unwrap();
        let changed = matches!(edge, Edge::Published | Edge::Serving);
        assert!(s.repair(&g, 1, 4, Schedule::Early, |e| e != edge).is_err());
        assert_eq!(witness(&s, &g).is_err(), changed);
        drop(s);
        let (correct, stale) = if changed {
            (&after, &old)
        } else {
            (&old, &after)
        };
        assert!(set.open_exchange(root.path(), stale, true, false).is_err());
        let (s, n) = set
            .open_exchange(root.path(), correct, true, false)
            .unwrap();
        assert!(s.lease(&g).is_err());
        assert_eq!(s.collect(&n).unwrap(), 1);
        witness(&s, &n).unwrap();
    }
}

#[test]
fn a_new_grant_does_not_allow_an_old_stage_and_active_marker_is_live() {
    let (root, digest, expected) = fixture();
    let (s, g) = pin(&digest)
        .open_exchange(root.path(), &expected, true, false)
        .unwrap();
    let mut rotated = None;
    assert!(
        s.repair(&g, 0, 1, Schedule::Early, |e| {
            if e == Edge::Staged {
                rotated = Some(s.rotate(&g).unwrap());
            }
            true
        })
        .is_err()
    );
    let n = rotated.unwrap();
    assert!(s.lease(&g).is_err());
    assert_eq!(s.collect(&n).unwrap(), 3);
    let marker = root.path().join("ACTIVE");
    fs::remove_file(&marker).unwrap();
    sealed(&marker, &expected.page());
    assert!(s.lease(&n).is_err());
}
