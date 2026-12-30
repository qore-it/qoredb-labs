//! Missing, corrupted, stale, denied, revoked, resurrection and range probes.

use super::fixtures::{HistoryStats, Snapshot, expected_outcome};
use super::history::{Outcome, Query, ReadContext, Version, lookup, oracle_skipping_deleted};
use super::page::{Access, Decoded, PageError, PageKind, PageStore};
use super::range::{RangeResult, range_at_pin};

pub(super) fn damage_suite(
    stats: &mut HistoryStats,
    snap: &Snapshot,
    store: &PageStore,
    query: Query,
    expected: &Outcome,
) {
    let Outcome::Selected {
        selector_page,
        deleted,
        ..
    } = expected
    else {
        return;
    };
    let nav_key = snap.pages.nav_key(0);
    let selector_key = snap.pages.selector_key(*selector_page);
    stats.damage_probes += 1;

    let mut damaged = store.clone();
    damaged.forget(nav_key);
    let result = lookup(&snap.pages, &damaged, query, ReadContext::normal());
    assert_eq!(
        result.outcome,
        Outcome::Failure {
            kind: PageKind::Nav,
            error: PageError::Missing
        }
    );
    stats.missing_nav_checks += 1;

    let mut damaged = store.clone();
    damaged.corrupt(nav_key, 0);
    let result = lookup(&snap.pages, &damaged, query, ReadContext::normal());
    assert_eq!(
        result.outcome,
        Outcome::Failure {
            kind: PageKind::Nav,
            error: PageError::Corrupted
        }
    );
    stats.corrupted_nav_checks += 1;

    let mut damaged = store.clone();
    damaged.make_stale(nav_key, snap.pages.generation + 50);
    let result = lookup(&snap.pages, &damaged, query, ReadContext::normal());
    assert_eq!(
        result.outcome,
        Outcome::Failure {
            kind: PageKind::Nav,
            error: PageError::Stale
        }
    );
    stats.stale_nav_checks += 1;

    let mut damaged = store.clone();
    damaged.forget(selector_key);
    let result = lookup(&snap.pages, &damaged, query, ReadContext::normal());
    assert_eq!(
        result.outcome,
        Outcome::Failure {
            kind: PageKind::Selector,
            error: PageError::Missing
        }
    );
    stats.missing_selector_checks += 1;

    let mut damaged = store.clone();
    damaged.corrupt(selector_key, 0);
    let result = lookup(&snap.pages, &damaged, query, ReadContext::normal());
    assert_eq!(
        result.outcome,
        Outcome::Failure {
            kind: PageKind::Selector,
            error: PageError::Corrupted
        }
    );
    stats.corrupted_selector_checks += 1;

    let mut damaged = store.clone();
    damaged.make_stale(selector_key, snap.pages.generation + 50);
    let result = lookup(&snap.pages, &damaged, query, ReadContext::normal());
    assert_eq!(
        result.outcome,
        Outcome::Failure {
            kind: PageKind::Selector,
            error: PageError::Stale
        }
    );
    stats.stale_selector_checks += 1;

    let mut denied = ReadContext::normal();
    denied.access = Access::Denied;
    let result = lookup(&snap.pages, store, query, denied);
    assert!(matches!(
        result.outcome,
        Outcome::Failure {
            kind: PageKind::Nav,
            error: PageError::Denied
        }
    ));
    assert_eq!(
        store.read(selector_key, Access::Denied),
        Err(PageError::Denied)
    );
    stats.denied_nav_checks += 1;
    stats.denied_selector_checks += 1;

    let mut revoked = ReadContext::normal();
    revoked.revoked = true;
    let result = lookup(&snap.pages, store, query, revoked);
    assert_eq!(result.outcome, Outcome::Revoked);
    stats.revoked_checks += 1;

    if snap.pages.trusted_count > 0 {
        let mut empty = store.clone();
        empty.write_nav(nav_key, snap.pages.nav_pages, &[]);
        let false_absence = lookup(&snap.pages, &empty, query, ReadContext::normal());
        assert_eq!(
            false_absence.outcome,
            Outcome::Failure {
                kind: PageKind::Nav,
                error: PageError::Incomplete
            }
        );
        assert_ne!(&false_absence.outcome, expected);
        stats.false_negative_rejected += 1;
        stats.incomplete_nav_checks += 1;
    }
    if *deleted {
        let pin = match query {
            Query::Latest { pin } => pin,
            Query::Effective { .. } => u64::MAX,
        };
        let older = oracle_skipping_deleted(&snap.pages.versions, pin);
        let resurrecting = expected_outcome(&snap.pages, older);
        if &resurrecting != expected {
            stats.resurrection_controls_rejected += 1;
            if older.is_some_and(|old| {
                !old.deleted
                    && old.id
                        != match expected {
                            Outcome::Selected { version_id, .. } => *version_id,
                            _ => u32::MAX,
                        }
            }) {
                stats.resurrecting_older_live_controls += 1;
            }
        }
    }
}

pub(super) fn range_suite(stats: &mut HistoryStats, snap: &Snapshot, store: &PageStore) {
    let versions = &snap.pages.versions;
    if versions.is_empty() {
        return;
    }
    let first = versions[0].recorded;
    let last = versions[versions.len() - 1].recorded;
    let middle = versions[versions.len() / 2].recorded;
    let range = range_at_pin(&snap.pages, store, first, middle, 8, ReadContext::normal());
    match range {
        RangeResult::Done {
            versions: got,
            reads,
        } => {
            let expected: Vec<Version> = versions
                .iter()
                .filter(|v| v.recorded >= first && v.recorded <= middle)
                .cloned()
                .collect();
            assert_eq!(got, expected);
            assert!(reads.nav_pages >= 1 && reads.selector_pages >= 1);
            stats.range_checks += 1;
        }
        other => panic!("range lookup failed: {other:?}"),
    }
    // A bounded range completely inside a sparse recorded gap is explicitly empty.
    let mut gap_pair = None;
    for pair in versions.windows(2) {
        if pair[1].recorded > pair[0].recorded + 2 {
            gap_pair = Some((pair[0].recorded + 1, pair[1].recorded - 1));
            break;
        }
    }
    if let Some((from, to)) = gap_pair {
        let gap = range_at_pin(&snap.pages, store, from, to, 8, ReadContext::normal());
        assert!(matches!(gap, RangeResult::Empty { .. }));
        stats.range_gap_empty_checks += 1;
    }
    if versions.len() > 6 {
        let refused = range_at_pin(&snap.pages, store, first, last, 1, ReadContext::normal());
        assert!(matches!(refused, RangeResult::Refused { .. }));
        stats.range_refused_checks += 1;
    }
    let mut missing = store.clone();
    missing.forget(snap.pages.nav_key(0));
    let failed = range_at_pin(
        &snap.pages,
        &missing,
        first,
        middle,
        8,
        ReadContext::normal(),
    );
    assert!(matches!(
        failed,
        RangeResult::Failure {
            kind: PageKind::Nav,
            error: PageError::Missing,
            ..
        }
    ));
    stats.range_missing_checks += 1;
    let selector_key = snap.pages.selector_key(0);
    let mut corrupt = store.clone();
    corrupt.corrupt(selector_key, 0);
    let failed = range_at_pin(&snap.pages, &corrupt, first, last, 8, ReadContext::normal());
    assert!(matches!(
        failed,
        RangeResult::Failure {
            error: PageError::Corrupted,
            ..
        }
    ));
    stats.range_corrupted_checks += 1;
    // Valid count and checksum, but the two planes disagree.
    let mut shifted = store.clone();
    let Decoded::Selector(mut entries) = store.read(selector_key, Access::Present).unwrap() else {
        unreachable!()
    };
    entries[0].effective ^= 1;
    shifted.write_selector(selector_key, snap.pages.selector_pages, &entries);
    assert!(matches!(
        range_at_pin(
            &snap.pages,
            &shifted,
            first,
            middle,
            8,
            ReadContext::normal()
        ),
        RangeResult::Failure {
            kind: PageKind::Selector,
            error: PageError::Stale,
            ..
        }
    ));
    let mut empty = store.clone();
    empty.write_nav(snap.pages.nav_key(0), snap.pages.nav_pages, &[]);
    let failed = range_at_pin(&snap.pages, &empty, first, middle, 8, ReadContext::normal());
    assert!(matches!(
        failed,
        RangeResult::Failure {
            kind: PageKind::Nav,
            error: PageError::Incomplete,
            ..
        }
    ));
    stats.range_incomplete_checks += 1;
}
