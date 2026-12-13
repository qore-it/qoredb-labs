//! Cohort decisions over a real branch store.

use super::*;

#[test]
fn one_cohort_agrees_across_modes_with_ordered_slots() {
    let (_dir, mut db) = open();
    let base = seed(
        &mut db,
        1,
        vec![put_doc(1, 10, "red"), put_doc(2, 20, "green")],
    );
    let red = seen(&mut db, &base, 1, Select::Latest);
    let green = seen(&mut db, &base, 2, Select::Latest);
    assert!(red.is_some() && green.is_some());
    let requests = vec![
        attempt(
            101,
            &base,
            vec![witness(1, Select::Latest, red)],
            vec![put_doc(3, 30, "blue")],
            vec![],
        ),
        attempt(
            102,
            &base,
            vec![witness(1, Select::Latest, red)],
            vec![put_doc(5, 30, "ash")],
            vec![],
        ),
        attempt(103, &base, vec![], vec![put_doc(5, 31, "ash")], vec![5]),
        attempt(
            104,
            &base,
            vec![witness(2, Select::Latest, green)],
            vec![],
            vec![],
        ),
    ];
    let start = base.cut.through + 1;
    let serial = db.plan(Mode::Serial, &requests).unwrap();
    let ordered = db.plan(Mode::Ordered, &requests).unwrap();
    let parallel = db.plan(Mode::Parallel, &requests).unwrap();
    assert_eq!(serial.outcomes, ordered.outcomes);
    assert_eq!(serial.outcomes, parallel.outcomes);
    assert_eq!(serial.reused, vec![false; 4]);
    assert_eq!(
        verdicts(&serial),
        [
            Verdict::Committed,
            Verdict::Committed,
            Verdict::Exists,
            Verdict::ReadOnly
        ]
    );
    for (index, decision) in serial.outcomes.iter().enumerate() {
        assert_eq!(decision.receipt.sequence, start + index as u64);
        assert_eq!(decision.receipt.store_id, base.cut.domain);
    }
    assert_eq!(serial.outcomes[0].receipt.events, 1);
    assert_eq!(serial.outcomes[2].receipt.events, 0);
    // Serial probes every witness; the shared paths probe three distinct points.
    assert_eq!((serial.work.probes, serial.work.hits), (4, 0));
    assert_eq!((ordered.work.probes, ordered.work.hits), (3, 1));
    assert_eq!((parallel.work.probes, parallel.work.hits), (3, 1));
    assert_eq!(parallel.work.levels, 2);
    assert!(parallel.work.workers >= 1 && parallel.work.workers <= 3);
    assert_eq!(serial.work.edges, 1);
    assert_eq!(ordered.work.edges, serial.work.edges);
    assert_eq!(parallel.work.edges, serial.work.edges);
}

#[test]
fn effective_witnesses_respect_the_bound_and_the_later_tie() {
    let (_dir, mut db) = open();
    seed(&mut db, 1, vec![put_doc(1, 10, "red")]);
    let base = seed(&mut db, 2, vec![put_doc(1, 20, "blue")]);
    let early = seen(&mut db, &base, 1, Select::Effective(15));
    let late = seen(&mut db, &base, 1, Select::Effective(30));
    let latest = seen(&mut db, &base, 1, Select::Latest);
    assert_ne!(early, latest);
    assert_eq!(late, latest);
    let requests = vec![
        attempt(201, &base, vec![], vec![put_doc(1, 30, "ash")], vec![]),
        attempt(
            202,
            &base,
            vec![witness(1, Select::Effective(15), early)],
            vec![],
            vec![],
        ),
        attempt(
            203,
            &base,
            vec![witness(1, Select::Effective(30), late)],
            vec![],
            vec![],
        ),
        attempt(
            204,
            &base,
            vec![witness(1, Select::Latest, latest)],
            vec![],
            vec![],
        ),
    ];
    for mode in MODES {
        let batch = db.plan(mode, &requests).unwrap();
        assert_eq!(
            verdicts(&batch),
            [
                Verdict::Committed,
                Verdict::ReadOnly,
                Verdict::Conflict,
                Verdict::Conflict
            ],
            "{mode:?}"
        );
    }
}

#[test]
fn equal_effective_time_prefers_the_later_recorded_version() {
    let (_dir, mut db) = open();
    seed(&mut db, 1, vec![put_doc(1, 10, "red")]);
    let base = seed(&mut db, 2, vec![put_doc(1, 20, "blue")]);
    let at = seen(&mut db, &base, 1, Select::Effective(20));
    let below = seen(&mut db, &base, 1, Select::Effective(19));
    let requests = vec![
        attempt(301, &base, vec![], vec![put_doc(1, 20, "ash")], vec![]),
        attempt(
            302,
            &base,
            vec![witness(1, Select::Effective(20), at)],
            vec![],
            vec![],
        ),
        attempt(
            303,
            &base,
            vec![witness(1, Select::Effective(19), below)],
            vec![],
            vec![],
        ),
        attempt(
            304,
            &base,
            vec![witness(1, Select::Latest, at)],
            vec![],
            vec![],
        ),
    ];
    for mode in MODES {
        let batch = db.plan(mode, &requests).unwrap();
        assert_eq!(
            verdicts(&batch),
            [
                Verdict::Committed,
                Verdict::Conflict,
                Verdict::ReadOnly,
                Verdict::Conflict
            ],
            "{mode:?}"
        );
    }
}

#[test]
fn a_stale_policy_base_is_durable_and_reads_nothing() {
    let (_dir, mut db) = open();
    let base = db.view(0, 0, None).unwrap();
    policy(&mut db, 1, Rule::Deny(2, true), &base);
    let current = db.view(0, 0, None).unwrap();
    assert_ne!(base.policy, current.policy);
    let requests = vec![attempt(
        401,
        &base,
        vec![witness(2, Select::Latest, None)],
        vec![put_doc(7, 30, "x")],
        vec![],
    )];
    for mode in MODES {
        let batch = db.plan(mode, &requests).unwrap();
        assert_eq!(batch.outcomes[0].verdict, Verdict::Policy, "{mode:?}");
        assert_eq!(batch.outcomes[0].receipt.events, 0);
        assert_eq!(batch.outcomes[0].receipt.sequence, current.cut.through + 1);
        assert_eq!(batch.work.probes, 0, "a policy abort must not re-read");
    }
}

#[test]
fn aborted_cohort_writes_do_not_invalidate_later_reads() {
    let (_dir, mut db) = open();
    let base = seed(
        &mut db,
        1,
        vec![put_doc(1, 10, "red"), put_doc(6, 20, "green")],
    );
    let red = seen(&mut db, &base, 1, Select::Latest).unwrap();
    let green = seen(&mut db, &base, 6, Select::Latest);
    let requests = vec![
        // The version identity belongs to key 1, so this observation is stale.
        attempt(
            801,
            &base,
            vec![witness(6, Select::Latest, Some(red))],
            vec![put_doc(6, 31, "ash")],
            vec![],
        ),
        attempt(
            802,
            &base,
            vec![witness(6, Select::Latest, green)],
            vec![],
            vec![],
        ),
        attempt(
            803,
            &base,
            vec![witness(6, Select::Latest, green)],
            vec![],
            vec![],
        ),
    ];
    for mode in MODES {
        let batch = db.plan(mode, &requests).unwrap();
        assert_eq!(
            verdicts(&batch),
            [Verdict::Conflict, Verdict::ReadOnly, Verdict::ReadOnly],
            "{mode:?}"
        );
    }
}

#[test]
fn a_later_input_in_a_lower_level_cannot_invalidate_an_earlier_read() {
    let (_dir, mut db) = open();
    let base = seed(
        &mut db,
        1,
        vec![put_doc(1, 10, "red"), put_doc(2, 20, "green")],
    );
    let wrong = seen(&mut db, &base, 2, Select::Latest);
    // Input 0 aborts, yet its write of key 3 still creates a dependency edge for
    // input 1, which lands in level 1 while the blind put (input 2) stays in level 0.
    let requests = vec![
        attempt(
            1101,
            &base,
            vec![witness(1, Select::Latest, wrong)],
            vec![put_doc(3, 30, "x")],
            vec![],
        ),
        attempt(
            1102,
            &base,
            vec![witness(3, Select::Latest, None)],
            vec![],
            vec![],
        ),
        attempt(1103, &base, vec![], vec![put_doc(3, 31, "y")], vec![]),
    ];
    let parallel = db.plan(Mode::Parallel, &requests).unwrap();
    assert_eq!(parallel.work.levels, 2);
    for mode in MODES {
        let batch = db.plan(mode, &requests).unwrap();
        assert_eq!(
            verdicts(&batch),
            [Verdict::Conflict, Verdict::ReadOnly, Verdict::Committed],
            "{mode:?}"
        );
        assert_eq!(batch.work.edges, 1, "{mode:?}");
    }
}

#[test]
fn blind_puts_commit_and_later_reads_of_them_conflict() {
    let (_dir, mut db) = open();
    let base = seed(&mut db, 1, vec![put_doc(1, 10, "red")]);
    let red = seen(&mut db, &base, 1, Select::Latest);
    let absent = seen(&mut db, &base, 4, Select::Latest);
    assert_eq!(absent, None);
    let requests = vec![
        attempt(901, &base, vec![], vec![put_doc(4, 10, "ash")], vec![]),
        attempt(902, &base, vec![], vec![put_doc(4, 11, "ash")], vec![]),
        attempt(
            903,
            &base,
            vec![witness(4, Select::Latest, absent)],
            vec![],
            vec![],
        ),
        attempt(
            904,
            &base,
            vec![witness(1, Select::Latest, red)],
            vec![put_doc(8, 12, "x")],
            vec![],
        ),
    ];
    for mode in MODES {
        let batch = db.plan(mode, &requests).unwrap();
        assert_eq!(
            verdicts(&batch),
            [
                Verdict::Committed,
                Verdict::Committed,
                Verdict::Conflict,
                Verdict::Committed
            ],
            "{mode:?}"
        );
    }
}

#[test]
fn uniqueness_sees_a_tombstone_in_the_visible_history() {
    let (_dir, mut db) = open();
    seed(&mut db, 1, vec![put_doc(5, 10, "red")]);
    let before = db.view(0, 0, None).unwrap();
    db.commit(
        0,
        &Request {
            id: 2,
            base: before,
            action: Action::Update(vec![tombstone(5, 20)]),
        },
    )
    .unwrap();
    let base = db.view(0, 0, None).unwrap();
    assert!(seen(&mut db, &base, 5, Select::Latest).is_some());
    for mode in MODES {
        let batch = db
            .plan(
                mode,
                &[attempt(
                    1001,
                    &base,
                    vec![],
                    vec![put_doc(5, 30, "again")],
                    vec![5],
                )],
            )
            .unwrap();
        assert_eq!(batch.outcomes[0].verdict, Verdict::Exists, "{mode:?}");
    }
}

#[test]
fn cohort_shape_authority_and_write_policy_are_refused_before_deciding() {
    let (_dir, mut db) = open();
    let base = seed(&mut db, 1, vec![put_doc(1, 10, "red")]);
    assert_eq!(db.plan(Mode::Serial, &[]), Err(Error::Limit));
    let five: Vec<_> = (501..=505)
        .map(|id| attempt(id, &base, vec![], vec![put_doc(1, 30, "x")], vec![]))
        .collect();
    assert_eq!(db.plan(Mode::Ordered, &five), Err(Error::Limit));
    let duplicate = vec![
        attempt(601, &base, vec![], vec![put_doc(2, 30, "x")], vec![]),
        attempt(601, &base, vec![], vec![put_doc(3, 30, "x")], vec![]),
    ];
    assert_eq!(db.plan(Mode::Serial, &duplicate), Err(Error::Invalid));

    let current = db.view(0, 0, None).unwrap();
    policy(&mut db, 2, Rule::Erase(2), &current);
    let erased = db.view(0, 0, None).unwrap();
    assert_eq!(
        db.plan(
            Mode::Serial,
            &[attempt(
                701,
                &erased,
                vec![],
                vec![put_doc(2, 40, "x")],
                vec![]
            )]
        ),
        Err(Error::Erased)
    );

    policy(&mut db, 3, Rule::Deny(3, true), &erased);
    let denied = db.view(0, 0, None).unwrap();
    assert_eq!(
        db.plan(
            Mode::Serial,
            &[attempt(
                702,
                &denied,
                vec![],
                vec![put_doc(3, 40, "x")],
                vec![]
            )]
        ),
        Err(Error::Forbidden)
    );
}
