//! Decision rules exercised without a store.

use super::*;

#[test]
fn witness_changes_match_an_independent_selection_model() {
    let version = |transaction: u64, ordinal: u16, time: i64| {
        (
            VersionId {
                transaction,
                ordinal,
            },
            time,
        )
    };
    let store = |transaction: u64, ordinal: u16, time: i64| {
        Observed::Version(
            VersionId {
                transaction,
                ordinal,
            },
            time,
        )
    };
    let latest = vec![
        Observed::Absent,
        store(1, 0, 10),
        store(2, 0, 10),
        store(3, 1, 40),
    ];
    let effective = vec![
        Observed::Absent,
        store(1, 0, 10),
        store(2, 1, 20),
        store(3, 0, 30),
    ];
    let sentries = vec![
        vec![],
        vec![Sentry {
            key: 1,
            time: 5,
            slot: 100,
        }],
        vec![Sentry {
            key: 1,
            time: 10,
            slot: 101,
        }],
        vec![Sentry {
            key: 1,
            time: 20,
            slot: 102,
        }],
        vec![Sentry {
            key: 1,
            time: 30,
            slot: 103,
        }],
        vec![Sentry {
            key: 1,
            time: 40,
            slot: 104,
        }],
        vec![
            Sentry {
                key: 1,
                time: 10,
                slot: 100,
            },
            Sentry {
                key: 1,
                time: 30,
                slot: 101,
            },
        ],
        vec![Sentry {
            key: 2,
            time: 10,
            slot: 100,
        }],
    ];
    let seen = [
        None,
        Some(version(1, 0, 10)),
        Some(version(2, 1, 20)),
        Some(version(3, 0, 30)),
        Some(version(9, 0, 15)),
    ];
    let mut cases = 0;
    for select in [Select::Latest, Select::Effective(30)] {
        let pools = if select == Select::Latest {
            &latest
        } else {
            &effective
        };
        for &current in pools {
            for earlier in &sentries {
                for &observation in &seen {
                    let probe = Witness {
                        key: 1,
                        select,
                        seen: observation,
                    };
                    assert_eq!(
                        witness_changed(&probe, current, earlier),
                        oracle(&probe, current, earlier),
                        "{probe:?} at {current:?} with {earlier:?}"
                    );
                    cases += 1;
                }
            }
        }
    }
    assert!(cases >= 300, "the finite sweep covered {cases} cases");
}

/// Independent model: rebuild the selected version from store and cohort versions.
fn oracle(witness: &Witness, current: Observed, earlier: &[Sentry]) -> bool {
    let bound = match witness.select {
        Select::Latest => None,
        Select::Effective(at) => Some(at),
        _ => return true,
    };
    // Latest ranks by position only, so store and cohort versions share a stamp.
    let stamp = |time: i64| bound.map_or(0, |_| time);
    let mut pool = Vec::new();
    if let Some((id, time)) = current.tuple()
        && bound.is_none_or(|at| time <= at)
    {
        pool.push((stamp(time), id.transaction, Some((id, time))));
    }
    for sentry in earlier.iter().filter(|one| one.key == witness.key) {
        if bound.is_none_or(|at| sentry.time <= at) {
            pool.push((stamp(sentry.time), sentry.slot, None));
        }
    }
    match pool.into_iter().max_by_key(|row| (row.0, row.1)) {
        None => witness.seen.is_some(),
        // A cohort version did not exist at decision time, so it is never observed.
        Some((_, _, None)) => true,
        Some((_, _, Some(identity))) => witness.seen != Some(identity),
    }
}

#[test]
fn uniqueness_is_never_inferred_from_absence_alone() {
    let tombstone = Observed::Version(
        VersionId {
            transaction: 1,
            ordinal: 0,
        },
        20,
    );
    for current in [Observed::Absent, tombstone] {
        for earlier in [
            vec![],
            vec![Sentry {
                key: 4,
                time: 30,
                slot: 100,
            }],
            vec![Sentry {
                key: 5,
                time: 30,
                slot: 100,
            }],
        ] {
            let cohort_used = earlier.iter().any(|one| one.key == 4);
            let want = current != Observed::Absent || cohort_used;
            assert_eq!(unique_used(4, current, &earlier), want);
        }
    }
}

#[test]
fn verdict_priority_is_conflict_then_exists_then_readonly_then_committed() {
    let base = dummy();
    let id = VersionId {
        transaction: 1,
        ordinal: 0,
    };
    let other = VersionId {
        transaction: 9,
        ordinal: 0,
    };
    let observed = vec![Observed::Version(id, 10)];
    let unchanged = vec![witness(1, Select::Latest, Some((id, 10)))];
    let changed = vec![witness(1, Select::Latest, Some((other, 10)))];
    let written = || vec![put_doc(3, 30, "x")];

    // A stale observation outranks a uniqueness key that would otherwise commit.
    assert_eq!(
        decide(
            &attempt(1, &base, changed.clone(), written(), vec![9]),
            &observed,
            &[Observed::Absent],
            &[]
        ),
        Verdict::Conflict
    );
    // A conflict also outranks a read-only abort.
    assert_eq!(
        decide(
            &attempt(1, &base, changed, vec![], vec![]),
            &observed,
            &[],
            &[]
        ),
        Verdict::Conflict
    );
    // An earlier cohort write invalidates a newest read without a store change.
    assert_eq!(
        decide(
            &attempt(1, &base, unchanged.clone(), written(), vec![]),
            &observed,
            &[],
            &[Sentry {
                key: 1,
                time: 10,
                slot: 100
            }]
        ),
        Verdict::Conflict
    );
    // A used key outranks a committed put.
    assert_eq!(
        decide(
            &attempt(1, &base, unchanged.clone(), written(), vec![3]),
            &observed,
            &[Observed::Version(id, 20)],
            &[]
        ),
        Verdict::Exists
    );
    // An unused key commits.
    assert_eq!(
        decide(
            &attempt(1, &base, unchanged.clone(), written(), vec![3]),
            &observed,
            &[Observed::Absent],
            &[]
        ),
        Verdict::Committed
    );
    // An unrelated earlier cohort write leaves the read intact.
    assert_eq!(
        decide(
            &attempt(1, &base, unchanged.clone(), written(), vec![3]),
            &observed,
            &[Observed::Absent],
            &[Sentry {
                key: 5,
                time: 40,
                slot: 100
            }]
        ),
        Verdict::Committed
    );
    // No writes and no conflict is read-only.
    assert_eq!(
        decide(
            &attempt(1, &base, unchanged, vec![], vec![]),
            &observed,
            &[],
            &[]
        ),
        Verdict::ReadOnly
    );
}
