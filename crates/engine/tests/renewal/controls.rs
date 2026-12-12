use super::*;

fn switched(scheme: Scheme) -> Slot {
    let mut slot = Slot::new(scheme);
    let mut work = MoveWork::default();
    let pack = slot.stage(&mut work).unwrap();
    slot.seal(pack, &mut work).unwrap();
    slot.switch(&mut work).unwrap();
    slot
}

#[test]
fn incomplete_wrong_or_unsealed_replacement_cannot_publish() {
    for scheme in SCHEMES {
        let mut slot = Slot::new(scheme);
        let mut work = MoveWork::default();
        let copy = slot.stage(&mut work).unwrap();
        assert_eq!(slot.switch(&mut work), Err(Error::Coverage));
        let mut short = copy.clone();
        short.0.pop();
        assert_eq!(slot.seal(short, &mut work), Err(Error::Coverage));
        let mut wrong = copy.clone();
        wrong.0[0] = wrong.0[1];
        assert_eq!(slot.seal(wrong, &mut work), Err(Error::Coverage));
        slot.seal(copy, &mut work).unwrap();
        slot.fallback = None;
        assert_eq!(slot.switch(&mut work), Err(Error::Coverage));
        assert_eq!(slot.current, Original);
        assert!(slot.locate().is_ok());
    }
}

#[test]
fn retirement_rechecks_both_destinations_and_guard_evidence() {
    for scheme in SCHEMES {
        let mut work = MoveWork::default();
        for primary in [true, false] {
            let mut slot = switched(scheme);
            let damaged = if primary {
                &mut slot.replacement
            } else {
                &mut slot.fallback
            };
            damaged.as_mut().unwrap().0.pop();
            slot.restart();
            assert_eq!(slot.retire(&mut work), Err(Error::Coverage));
            assert!(slot.original.is_some());
            assert_eq!(slot.locate().unwrap().manifest(), slot.expected);
        }
        let mut slot = switched(scheme);
        slot.old_guards = None;
        slot.restart();
        assert_eq!(slot.retire(&mut work), Err(Error::Guard));
        assert!(slot.original.is_some());
        slot.fallback = None;
        slot.replacement = None;
        assert!(matches!(slot.locate(), Err(Error::Coverage)));
    }
}

#[test]
fn missing_companion_never_produces_a_partial_feed() {
    let slot = switched(Scheme::Reverse);
    let policy = Policy::initial();
    let mut catalog = Catalog::base();
    catalog.companion.as_mut().unwrap().0.pop();
    let active = slot.locate().unwrap();
    assert_eq!(
        catalog.open(active, policy, Some(&policy)).unwrap_err(),
        Error::Coverage
    );
    catalog.companion = None;
    assert_eq!(
        catalog.open(active, policy, Some(&policy)).unwrap_err(),
        Error::Coverage
    );
}

#[test]
fn a_self_consistent_but_foreign_extent_is_not_coverage() {
    let mut slot = switched(Scheme::Frontier);
    let catalog = Catalog::base();
    let policy = Policy::initial();
    let other = catalog.companion.clone().unwrap();
    slot.expected = other.manifest();
    slot.replacement = Some(other);
    assert_eq!(
        catalog
            .open(slot.locate().unwrap(), policy, Some(&policy))
            .unwrap_err(),
        Error::Coverage
    );
    slot.replacement = None;
    assert_eq!(
        slot.borrow(Replacement, &mut Work::default()),
        Err(Error::Coverage)
    );
}

#[test]
fn highest_completion_or_a_replayed_decrement_can_release_a_live_reader() {
    for scheme in SCHEMES {
        let mut slot = Slot::new(scheme);
        let mut work = Work::default();
        let mut movement = MoveWork::default();
        let [held, second, last] = [(); 3].map(|()| slot.borrow(Original, &mut work).unwrap());
        let pack = slot.stage(&mut movement).unwrap();
        slot.seal(pack, &mut movement).unwrap();
        slot.switch(&mut movement).unwrap();
        let mut unkeyed_count = 3;
        let mut highest = 0;
        for ticket in [last, last, second] {
            unkeyed_count -= 1;
            highest = highest.max(ticket.1);
            slot.release(ticket, &mut work).unwrap();
            slot.restart();
            assert_eq!(slot.retire(&mut movement), Err(Error::Busy));
        }
        assert_eq!((highest, unkeyed_count), (3, 0));
        assert!(slot.held(held).is_ok());
        for n in [0, 4] {
            assert_eq!(slot.release(Ticket(Original, n), &mut work), Ok(false));
        }
        assert_eq!(slot.release(held, &mut work), Ok(true));
        assert_eq!(slot.retire(&mut movement), Ok(true));
    }
}

#[test]
fn stalled_first_borrow_leaves_debt_for_completed_readers() {
    for scheme in SCHEMES {
        let mut slot = Slot::new(scheme);
        let mut work = Work::default();
        let oldest = slot.borrow(Original, &mut work).unwrap();
        for completed in 1..=2 {
            let transient = slot.borrow(Original, &mut work).unwrap();
            assert!(slot.release(transient, &mut work).unwrap());
            let expected = match scheme {
                Scheme::Reverse => 1,
                Scheme::Frontier => completed,
            };
            assert_eq!(slot.old_guards.as_ref().unwrap().entries(), expected);
            assert!(slot.held(oldest).is_ok());
        }
        let mut movement = MoveWork::default();
        let pack = slot.stage(&mut movement).unwrap();
        slot.seal(pack, &mut movement).unwrap();
        slot.switch(&mut movement).unwrap();
        assert_eq!(slot.retire(&mut movement), Err(Error::Busy));
        let before = work.index_writes + work.frontier_writes;
        assert!(slot.release(oldest, &mut work).unwrap());
        let cleanup = work.index_writes + work.frontier_writes - before;
        assert_eq!(cleanup, if scheme == Scheme::Reverse { 1 } else { 3 });
        assert_eq!(slot.retire(&mut movement), Ok(true));
    }
}

#[test]
fn either_side_of_the_switch_fences_a_stale_acquisition() {
    for scheme in SCHEMES {
        for admitted_first in [true, false] {
            let mut slot = Slot::new(scheme);
            let mut movement = MoveWork::default();
            let mut work = Work::default();
            let pack = slot.stage(&mut movement).unwrap();
            slot.seal(pack, &mut movement).unwrap();
            let hint = slot.current;
            let guard = admitted_first.then(|| slot.borrow(hint, &mut work).unwrap());
            slot.switch(&mut movement).unwrap();
            assert_eq!(slot.borrow(hint, &mut work), Err(Error::Stale));
            if let Some(ticket) = guard {
                assert_eq!(slot.retire(&mut movement), Err(Error::Busy));
                assert_eq!(slot.release(ticket, &mut work), Ok(true));
            }
            assert_eq!(slot.retire(&mut movement), Ok(true));
        }
    }
}

#[test]
fn a_snapshot_cannot_witness_its_own_erasure_freshness() {
    let mut slot = Slot::new(Scheme::Frontier);
    let held = slot.borrow(Original, &mut Work::default()).unwrap();
    let mut current = Policy::initial();
    let backup = Backup {
        original: slot.locate().unwrap().clone(),
        manifest: slot.expected,
        catalog: Catalog::base(),
        old_policy: current,
    };
    let old = backup.old_policy;
    let target = (2, 1);
    assert_eq!(
        backup.restore(old, Some(&current)).unwrap().exact(target),
        Live(target, 3)
    );
    current.erase();
    let unsafe_restore = backup.restore(old, Some(&old)).unwrap();
    assert_eq!(unsafe_restore.exact(target), Live(target, 3));
    assert_eq!(
        backup.restore(old, Some(&current)).unwrap_err(),
        Error::Policy
    );
    let active = slot.held(held).unwrap();
    assert_eq!(
        backup
            .catalog
            .open(active, old, Some(&current))
            .unwrap_err(),
        Error::Policy
    );
    let restored = backup.restore(current, Some(&current)).unwrap();
    assert_eq!(restored.exact(target), NotRetained(target));
    assert_eq!(restored.point(Cut::Main(2), 'B', None), NotRetained(target));
    assert_eq!(restored.point(Cut::Main(1), 'B', None), Live((1, 1), 4));
}
