use super::*;

fn variants() -> impl Iterator<Item = Design> {
    [Design::Forward, Design::Colocate, Design::Summary]
        .into_iter()
        .chain((0..64).map(Design::Index))
}

fn pointer(window: usize) -> Pointer {
    Pointer {
        window,
        revision: 1,
    }
}

fn request() -> Intent {
    Intent {
        id: 7,
        scope: MAIN,
        amount: 2,
    }
}

fn apply(source: &mut Source, owner: &mut Owner, changes: &[Change]) {
    let (next, packet) = source.stage(changes);
    owner.install(&packet).unwrap();
    *source = next;
}

fn all_ranges(source: &Source, owner: &Owner) {
    let fence = owner.fence(source);
    if matches!(owner.design, Design::Index(_) | Design::Summary) {
        assert!(fence.primary.is_none());
    }
    for (window, span) in WINDOWS.iter().enumerate() {
        let proof = owner.read(fence, pointer(window)).unwrap();
        let expected = source.replay(*span);
        assert_eq!(proof.answer, expected);
        let admission = if expected.live == 0 {
            Ok(())
        } else {
            Err(Error::Occupied)
        };
        assert_eq!(owner.validate(&proof, fence, pointer(window)), admission);
    }
}

#[test]
fn incremental_covers_match_every_eight_key_membership() {
    for design in variants() {
        let mut source = Source::new(MAIN);
        let mut owner = Owner::build(design, &source);
        let mut previous = 0;
        for i in 0..256u16 {
            let mask = i ^ (i >> 1);
            if i != 0 {
                let key = (mask ^ previous).trailing_zeros() as u8;
                apply(
                    &mut source,
                    &mut owner,
                    &[event(key, 1, mask & (1 << key) != 0)],
                );
            }
            all_ranges(&source, &owner);
            for (window, span) in WINDOWS.iter().enumerate() {
                let count = (span.0..span.1)
                    .filter(|key| mask & (1 << key) != 0)
                    .count();
                let proof = owner.read(owner.fence(&source), pointer(window)).unwrap();
                assert_eq!(proof.answer.live as usize, count);
            }
            previous = mask;
        }
    }
}

#[test]
fn a_cancelled_phantom_still_invalidates_overlapping_predicates() {
    for design in variants() {
        let mut source = Source::new(MAIN);
        let mut owner = Owner::build(design, &source);
        let reads = [0, 1, 2, 3].map(|w| owner.read(owner.fence(&source), pointer(w)).unwrap());
        apply(
            &mut source,
            &mut owner,
            &[event(3, 1, true), event(3, 2, false)],
        );
        for (w, read) in reads.iter().enumerate() {
            let mut journal = Journal::default();
            let result = journal.publish(
                &owner,
                owner.fence(&source),
                pointer(w),
                read,
                request(),
                false,
            );
            if w == 2 {
                assert_eq!(result, Ok(1));
            } else {
                assert_eq!(result, Err(Error::Conflict));
                assert!(journal.0.is_empty());
            }
        }
        assert_eq!(source.events.len(), 2);
        all_ranges(&source, &owner);
    }
}

#[test]
fn a_late_correction_does_not_share_a_latest_or_sibling_guard() {
    for design in variants() {
        let mut parent = Source::new(MAIN);
        let mut owner = Owner::build(design, &parent);
        apply(
            &mut parent,
            &mut owner,
            &[event(2, 10, true), event(2, 30, false)],
        );
        let mut fork = parent.clone();
        fork.scope.branch = 1;
        let mut child = Owner::build(design, &fork);
        let old = owner.read(owner.fence(&parent), pointer(1)).unwrap();
        assert_eq!(old.answer.live, 0);
        assert_eq!(
            child.validate(&old, child.fence(&fork), pointer(1)),
            Err(Error::Scope)
        );
        apply(&mut fork, &mut child, &[event(2, 20, true)]);
        let mut temporal = fork.at_time(35);
        let as_of = Owner::build(design, &temporal);
        assert_eq!(
            child
                .read(child.fence(&fork), pointer(1))
                .unwrap()
                .answer
                .live,
            1
        );
        assert_eq!(
            as_of
                .read(as_of.fence(&temporal), pointer(1))
                .unwrap()
                .answer
                .live,
            0
        );
        if let Some(image) = child.image.as_ref() {
            assert_eq!(image.read(temporal.stamp(), 1), Err(Error::Scope));
        }
        temporal = fork.at_time(25);
        let mut history = Owner::build(design, &temporal);
        assert_eq!(
            history
                .read(history.fence(&temporal), pointer(1))
                .unwrap()
                .answer
                .live,
            1
        );
        apply(&mut temporal, &mut history, &[event(2, 20, false)]);
        all_ranges(&temporal, &history);
        assert_eq!(
            owner.validate(&old, owner.fence(&parent), pointer(1)),
            Ok(())
        );
        all_ranges(&parent, &owner);
        all_ranges(&fork, &child);
    }
}

#[test]
fn missing_or_partial_batches_cannot_advance_coverage() {
    for design in variants().filter(|d| matches!(d, Design::Summary | Design::Index(_))) {
        let source = Source::new(MAIN);
        let mut owner = Owner::build(design, &source);
        let prior = owner.read(owner.fence(&source), pointer(0)).unwrap();
        let (one, mut packet) = source.stage(&[event(1, 1, true), event(5, 1, true)]);
        let (two, next) = one.stage(&[event(9, 2, true)]);
        assert_eq!(owner.install(&next), Err(Error::Unavailable));
        assert!(matches!(
            owner.read(owner.fence(&two), pointer(0)),
            Err(Error::Unavailable)
        ));
        let missing = packet.updates.pop().unwrap();
        assert_eq!(owner.install(&packet), Err(Error::Unavailable));
        all_ranges(&source, &owner);
        assert_eq!(
            owner.validate(&prior, owner.fence(&one), pointer(0)),
            Err(Error::Unavailable)
        );
        assert!(matches!(
            owner.read(owner.fence(&one), pointer(2)),
            Err(Error::Unavailable)
        ));
        packet.updates.push(missing);
        owner.install(&packet).unwrap();
        let (divergent, _) = source.stage(&[event(9, 1, true), event(8, 1, true)]);
        assert!(owner.read(owner.fence(&divergent), pointer(0)).is_err());
        assert_eq!(
            owner.validate(&prior, owner.fence(&one), pointer(0)),
            Err(Error::Conflict)
        );
        assert!(owner.install(&packet).is_err());
        owner.install(&next).unwrap();
        all_ranges(&two, &owner);
    }
}

#[test]
fn replacement_at_the_same_cut_needs_new_proofs_and_complete_state() {
    for design in variants() {
        let mut source = Source::new(MAIN);
        let mut owner = Owner::build(design, &source);
        apply(
            &mut source,
            &mut owner,
            &[event(1, 1, true), event(3, 1, true)],
        );
        let at = source.stamp();
        let prior = owner.read(owner.fence(&source), pointer(2)).unwrap();
        owner.available = false;
        assert_eq!(
            owner.validate(&prior, owner.fence(&source), pointer(2)),
            Err(Error::Unavailable)
        );
        assert!(owner.read(owner.fence(&source), pointer(2)).is_err());
        let mirror = source.events.clone();
        let mut new_cut = at;
        new_cut.generation += 1;
        assert!(Source::restore(new_cut, &mirror[..1]).is_err());
        assert!(Source::restore(new_cut, &[mirror[1], mirror[0]]).is_err());
        let source = Source::restore(new_cut, &mirror).unwrap();
        let restored = Owner::build(design, &source);
        assert_eq!(source.stamp().through, at.through);
        assert_eq!(
            restored.validate(&prior, restored.fence(&source), pointer(2)),
            Err(Error::Scope)
        );
        if let Some(image) = &owner.image {
            assert_eq!(image.read(source.stamp(), 2), Err(Error::Scope));
        }
        all_ranges(&source, &restored);
    }
}

#[test]
fn pointer_changes_and_scope_drift_refuse_but_exact_lost_ack_replays() {
    for design in variants() {
        let source = Source::new(MAIN);
        let owner = Owner::build(design, &source);
        let fence = owner.fence(&source);
        let proof = owner.read(fence, pointer(1)).unwrap();
        let mut journal = Journal::default();
        for changed in [
            pointer(2),
            Pointer {
                window: 1,
                revision: 3,
            },
        ] {
            assert_eq!(
                journal.publish(&owner, fence, changed, &proof, request(), false),
                Err(Error::Scope)
            );
        }
        assert!(journal.0.is_empty());
        assert_eq!(
            journal.publish(&owner, fence, pointer(1), &proof, request(), true),
            Err(Error::Unknown)
        );
        let mut reopened = journal.clone();
        for scope in [
            Scope { domain: 2, ..MAIN },
            Scope { branch: 1, ..MAIN },
            Scope { policy: 2, ..MAIN },
            Scope {
                as_of: Some(1),
                ..MAIN
            },
        ] {
            let changed = Source::new(scope);
            let current = owner.fence(&changed);
            assert_eq!(
                owner.validate(&proof, current, pointer(1)),
                Err(Error::Scope)
            );
            assert_eq!(
                reopened.publish(&owner, current, pointer(1), &proof, request(), false),
                Err(Error::Scope)
            );
            if scope.domain == MAIN.domain {
                let changed_intent = Intent { scope, ..request() };
                assert_eq!(
                    reopened.publish(&owner, current, pointer(1), &proof, changed_intent, false),
                    Err(Error::Conflict)
                );
            }
        }
        let mut new_cut = source.stamp();
        new_cut.generation += 1;
        let moved = Source::restore(new_cut, &source.events).unwrap();
        let replacement = Owner::build(design, &moved);
        let latest = replacement.fence(&moved);
        assert_eq!(
            reopened.publish(&replacement, latest, pointer(2), &proof, request(), false),
            Ok(1)
        );
        let other = Intent {
            amount: 3,
            ..request()
        };
        assert_eq!(
            reopened.publish(&owner, fence, pointer(1), &proof, other, false),
            Err(Error::Conflict)
        );
        assert_eq!(reopened.0, vec![(request(), [-2, 2])]);
    }
}
