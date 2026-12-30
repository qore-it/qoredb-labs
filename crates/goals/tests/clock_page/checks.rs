//! Synthetic history validation against an independent full scan.

use std::collections::BTreeSet;

use super::damage::{damage_suite, range_suite};
pub use super::fixtures::HistoryStats;
use super::fixtures::{Event, Snapshot, cases, effective_bounds, expected_outcome, recorded_pins};
use super::history::{
    Operation, Outcome, Query, ReadContext, SnapshotPages, Version, lookup, oracle_effective,
    oracle_latest,
};
use super::page::{MAX_NAV_PAGES, NAV_CAPACITY, PageError, PageKind, PageStore};

fn check_lookup(
    stats: &mut HistoryStats,
    snap: &Snapshot,
    store: &PageStore,
    query: Query,
    expected: Option<&Version>,
) -> Outcome {
    let result = lookup(&snap.pages, store, query, ReadContext::normal());
    let expected = expected_outcome(&snap.pages, expected);
    assert_eq!(result.outcome, expected, "page/oracle mismatch {query:?}");
    stats.lookup_pairs += 1;
    if snap.pages.nav_pages > 1 {
        stats.multi_page_lookups += 1;
    }
    if let Outcome::Selected { deleted, .. } = &result.outcome {
        assert_eq!(result.reads.selector_pages, 1);
        assert_eq!(result.reads.nav_pages, expected_nav_reads(snap, query));
        let body = if !deleted { 2 } else { 0 };
        assert_eq!(result.reads.body_sectors, body);
        stats.selected_reads += 1;
        if *deleted {
            stats.deleted_winners += 1;
        } else {
            stats.live_winners += 1;
            assert_eq!(
                result.reads.bytes(),
                u64::from(result.reads.nav_pages + 1 + 2) * 512
            );
        }
    } else if result.outcome == Outcome::Absent {
        stats.absent_lookups += 1;
        assert_eq!(result.reads.selector_pages, 0);
    }
    if let Query::Effective { .. } = query
        && let Some(version) = expected_version(&snap.pages, &result.outcome)
    {
        let tied = snap
            .pages
            .versions
            .iter()
            .filter(|v| v.effective == version.effective)
            .count();
        if tied > 1 {
            stats.tie_lookups += 1;
            if snap
                .pages
                .versions
                .iter()
                .any(|v| v.effective == version.effective && v.operation == Operation::LateCorrect)
            {
                stats.late_tie_lookups += 1;
            }
        }
    }
    result.outcome
}

fn expected_nav_reads(snap: &Snapshot, query: Query) -> u32 {
    match query {
        Query::Effective { .. } => snap.pages.nav_pages.min(MAX_NAV_PAGES),
        Query::Latest { pin } => {
            let mut reads = 1;
            while reads < snap.pages.nav_pages.min(MAX_NAV_PAGES) {
                let start = (reads as usize - 1) * NAV_CAPACITY;
                let end = (start + NAV_CAPACITY).min(snap.pages.versions.len());
                let Some(last) = snap.pages.versions[start..end].last() else {
                    break;
                };
                if last.recorded >= pin {
                    break;
                }
                reads += 1;
            }
            reads
        }
    }
}

fn expected_version<'a>(pages: &'a SnapshotPages, outcome: &Outcome) -> Option<&'a Version> {
    let Outcome::Selected { version_id, .. } = outcome else {
        return None;
    };
    pages.versions.iter().find(|v| v.id == *version_id)
}

pub fn validate() -> HistoryStats {
    let mut stats = HistoryStats::default();
    let mut generation = 1u64;
    for case in cases() {
        stats.cases += 1;
        stats.branches += case.branches.len() as u64;
        let mut all_snapshots: Vec<Vec<Vec<Version>>> = Vec::new();
        let mut next_id = 0u32;
        for branch in &case.branches {
            let parent_before = branch.parent.map(|(parent_branch, parent_index)| {
                all_snapshots[parent_branch][parent_index].clone()
            });
            let mut current = parent_before.clone().unwrap_or_default();
            let mut snapshots = vec![current.clone()];
            for event in &branch.events {
                let (deleted, operation) = event.parts();
                match event {
                    Event::Delete { .. } => stats.deletes_seen += 1,
                    Event::Restore { .. } => stats.restores_seen += 1,
                    Event::LateCorrect { .. } => stats.corrections_seen += 1,
                    Event::Put { .. } => {}
                }
                let predecessor = current.last().map(|v| v.id);
                current.push(Version {
                    id: next_id,
                    recorded: event.recorded(),
                    effective: event.effective(),
                    deleted,
                    operation,
                    predecessor,
                });
                next_id += 1;
                snapshots.push(current.clone());
            }
            if let (Some((parent_branch, parent_index)), Some(before)) =
                (branch.parent, parent_before)
            {
                assert_eq!(all_snapshots[parent_branch][parent_index], before);
                stats.immutable_parent_checks += 1;
            }
            if branch.parent.is_some() {
                stats.inherited_snapshots += snapshots.len() as u64;
            } else {
                stats.base_snapshots += snapshots.len() as u64;
            }
            all_snapshots.push(snapshots);
        }
        stats.versions_created += u64::from(next_id);
        if let (Some(base), Some(sibling)) = (all_snapshots.first(), all_snapshots.get(1)) {
            assert_ne!(base.last(), sibling.last());
            stats.sibling_divergence_checks += 1;
        }
        let mut fork_parents = BTreeSet::new();
        for branch in &case.branches {
            if let Some((pb, pi)) = branch.parent {
                fork_parents.insert((pb, pi));
            }
        }
        let mut snapshots: Vec<Snapshot> = Vec::new();
        let mut store = PageStore::new();
        for (branch_index, branch_snapshots) in all_snapshots.iter().enumerate() {
            for (snapshot_index, versions) in branch_snapshots.iter().enumerate() {
                let pages = SnapshotPages::build(versions, generation, case.key);
                generation += 1;
                pages.install(&mut store);
                stats.nav_pages_built += u64::from(pages.nav_pages);
                stats.selector_pages_built += u64::from(pages.selector_pages);
                stats.nav_entries_built += versions.len() as u64;
                stats.selector_entries_built += versions.len() as u64;
                snapshots.push(Snapshot {
                    pages,
                    branch: branch_index,
                    index: snapshot_index,
                    fork_parent: fork_parents.contains(&(branch_index, snapshot_index)),
                });
            }
        }
        let mut candidates: Vec<(usize, Query, Outcome)> = Vec::new();
        for (snapshot_id, snap) in snapshots.iter().enumerate() {
            stats.snapshots += 1;
            let versions = &snap.pages.versions;
            let pins = recorded_pins(versions);
            let bounds = effective_bounds(versions);
            for pin in pins {
                let expected = oracle_latest(versions, pin);
                let outcome =
                    check_lookup(&mut stats, snap, &store, Query::Latest { pin }, expected);
                let min = versions.first().map(|v| v.recorded).unwrap_or(0);
                let max = versions.last().map(|v| v.recorded).unwrap_or(0);
                if pin > min && pin < max {
                    stats.pins_inside_history += 1;
                }
                if snap.fork_parent {
                    stats.old_fork_lookups += 1;
                }
                if matches!(outcome, Outcome::Selected { .. }) {
                    candidates.push((snapshot_id, Query::Latest { pin }, outcome));
                }
            }
            for bound in bounds {
                let expected = oracle_effective(versions, bound);
                let outcome = check_lookup(
                    &mut stats,
                    snap,
                    &store,
                    Query::Effective { bound },
                    expected,
                );
                if snap.fork_parent {
                    stats.old_fork_lookups += 1;
                }
                if matches!(outcome, Outcome::Selected { .. }) {
                    candidates.push((snapshot_id, Query::Effective { bound }, outcome));
                }
            }
        }
        let mut representative: Vec<(usize, Query, Outcome)> = Vec::new();
        let mut have_deleted = false;
        let mut have_live = false;
        let mut have_effective = false;
        let mut have_multi = false;
        for (snapshot_id, query, outcome) in candidates {
            let deleted = matches!(outcome, Outcome::Selected { deleted: true, .. });
            let live = matches!(outcome, Outcome::Selected { deleted: false, .. });
            let effective = matches!(query, Query::Effective { .. });
            let multi = snapshots[snapshot_id].pages.nav_pages > 1;
            let take = (deleted && !have_deleted)
                || (live && !have_live)
                || (effective && !have_effective)
                || (multi && !have_multi);
            if take && representative.len() < 12 {
                have_deleted |= deleted;
                have_live |= live;
                have_effective |= effective;
                have_multi |= multi;
                representative.push((snapshot_id, query, outcome));
            }
            if have_deleted
                && have_live
                && have_effective
                && have_multi
                && representative.len() >= 4
            {
                break;
            }
        }
        for (snapshot_id, query, outcome) in &representative {
            damage_suite(
                &mut stats,
                &snapshots[*snapshot_id],
                &store,
                *query,
                outcome,
            );
        }
        range_suite(&mut stats, snapshots.last().expect("snapshot"), &store);
        // Reopen and move every stored page, checking representative outcomes.
        let serialized = store.to_bytes();
        assert_eq!(serialized, store.to_bytes());
        let reopened = PageStore::from_bytes(&serialized).expect("reopen valid store");
        let moved = reopened.relocate(4096 * u64::from(case.key));
        assert_ne!(moved.base_sector, store.base_sector);
        for (snapshot_id, query, expected) in &representative {
            let snap = &snapshots[*snapshot_id];
            let again = lookup(&snap.pages, &reopened, *query, ReadContext::normal());
            assert_eq!(&again.outcome, expected);
            let shifted = lookup(&snap.pages, &moved, *query, ReadContext::normal());
            assert_eq!(&shifted.outcome, expected);
            stats.reopen_checks += 1;
            stats.move_checks += 1;
        }
        // A later append leaves old pins immutable and old pages stale for new pins.
        let old_pages = snapshots
            .iter()
            .filter(|snap| snap.branch == 0)
            .max_by_key(|snap| snap.index)
            .expect("base snapshot")
            .pages
            .clone();
        let last_versions = old_pages.versions.clone();
        let latest_recorded = last_versions.last().map(|v| v.recorded).unwrap_or(0);
        let mut appended_versions = last_versions.clone();
        appended_versions.push(Version {
            id: next_id,
            recorded: latest_recorded + 500,
            effective: -7,
            deleted: false,
            operation: Operation::LateCorrect,
            predecessor: last_versions.last().map(|v| v.id),
        });
        let new_pages = SnapshotPages::build(&appended_versions, generation, case.key);
        generation += 1;
        let mut appended_store = store.clone();
        new_pages.install(&mut appended_store);
        let old_result = lookup(
            &old_pages,
            &appended_store,
            Query::Latest {
                pin: latest_recorded,
            },
            ReadContext::normal(),
        );
        assert_eq!(
            old_result.outcome,
            expected_outcome(
                &old_pages,
                oracle_latest(&old_pages.versions, latest_recorded)
            )
        );
        stats.later_append_checks += 1;
        let new_result = lookup(
            &new_pages,
            &appended_store,
            Query::Effective { bound: -7 },
            ReadContext::normal(),
        );
        assert_eq!(
            new_result.outcome,
            expected_outcome(&new_pages, oracle_effective(&new_pages.versions, -7))
        );
        stats.later_append_checks += 1;
        let mut stale_store = appended_store.clone();
        stale_store.make_stale(new_pages.nav_key(0), old_pages.generation);
        let stale = lookup(
            &new_pages,
            &stale_store,
            Query::Latest {
                pin: latest_recorded + 500,
            },
            ReadContext::normal(),
        );
        assert_eq!(
            stale.outcome,
            Outcome::Failure {
                kind: PageKind::Nav,
                error: PageError::Stale
            }
        );
        stats.append_stale_checks += 1;
    }
    assert_eq!(stats.cases, 3);
    assert_eq!(stats.immutable_parent_checks, 1);
    assert!(stats.inherited_snapshots > 0);
    assert!(stats.selected_reads > 0);
    assert!(stats.deleted_winners > 0);
    assert!(stats.tie_lookups > 0);
    assert!(stats.late_tie_lookups > 0);
    assert!(stats.pins_inside_history > 0);
    assert!(stats.old_fork_lookups > 0);
    assert!(stats.multi_page_lookups > 0);
    assert!(stats.missing_nav_checks > 0);
    assert!(stats.corrupted_nav_checks > 0);
    assert!(stats.stale_nav_checks > 0);
    assert!(stats.missing_selector_checks > 0);
    assert!(stats.corrupted_selector_checks > 0);
    assert!(stats.stale_selector_checks > 0);
    assert!(stats.denied_nav_checks > 0);
    assert!(stats.denied_selector_checks > 0);
    assert!(stats.revoked_checks > 0);
    assert!(stats.false_negative_rejected > 0);
    assert!(stats.incomplete_nav_checks > 0);
    assert!(stats.resurrection_controls_rejected > 0);
    assert!(stats.reopen_checks > 0);
    assert!(stats.move_checks > 0);
    assert!(stats.later_append_checks > 0);
    assert!(stats.append_stale_checks > 0);
    assert!(stats.range_checks > 0);
    assert!(stats.range_gap_empty_checks > 0);
    assert!(stats.range_refused_checks > 0);
    assert!(stats.range_missing_checks > 0);
    assert!(stats.range_corrupted_checks > 0);
    assert!(stats.range_incomplete_checks > 0);
    stats
}
