//! Immutable version histories, sorted routes and real page-read scan checks.

use std::collections::BTreeMap;

use super::route::{
    LookupOutcome, Operation, PageAccess, PageStore, Query, RouteIndex, Version, lookup,
};

#[derive(Clone, Copy)]
enum Event {
    Put { effective: u32 },
    Delete { effective: u32 },
    Restore { effective: u32 },
    LateCorrect { effective: u32 },
}

#[derive(Clone)]
struct BranchSpec {
    parent: Option<(usize, usize)>,
    events: Vec<Event>,
}

struct Case {
    capacity: usize,
    branches: Vec<BranchSpec>,
}

pub struct HistoryStats {
    pub cases: u64,
    pub versions_created: u64,
    pub snapshots: u64,
    pub base_snapshots: u64,
    pub inherited_snapshots: u64,
    pub immutable_parent_checks: u64,
    pub lookup_pairs: u64,
    pub axis_lookups: u64,
    pub selected_reads: u64,
    pub agreements: u64,
    pub disagreements: u64,
    pub tie_lookups: u64,
    pub late_tie_lookups: u64,
    pub deleted_winners: u64,
    pub no_eligible: u64,
    pub deletes_seen: u64,
    pub restores_seen: u64,
    pub corrections_seen: u64,
    pub missing_page_checks: u64,
    pub missing_page_missing: u64,
    pub denied_checks: u64,
    pub denied_denied: u64,
    pub revoked_checks: u64,
    pub revoked_revoked: u64,
    pub false_negative_rejected: u64,
    pub resurrection_controls_rejected: u64,
    pub resurrecting_older_live_controls: u64,
    pub route_metadata_entries: u64,
    pub route_metadata_bits: u64,
}

fn scan_recorded(versions: &[Version]) -> Option<&Version> {
    versions.iter().max_by_key(|version| version.id)
}

fn scan_effective(versions: &[Version], bound: u32) -> Option<&Version> {
    versions
        .iter()
        .filter(|version| version.effective <= bound)
        .max_by_key(|version| (version.effective, version.id))
}

fn scan_recorded_skip_deleted(versions: &[Version]) -> Option<&Version> {
    versions
        .iter()
        .filter(|version| !version.deleted)
        .max_by_key(|version| version.id)
}

fn scan_effective_skip_deleted(versions: &[Version], bound: u32) -> Option<&Version> {
    versions
        .iter()
        .filter(|version| !version.deleted && version.effective <= bound)
        .max_by_key(|version| (version.effective, version.id))
}

fn outcome_for(version: Option<&Version>, capacity: usize) -> LookupOutcome {
    match version {
        None => LookupOutcome::Absent,
        Some(version) => LookupOutcome::Selected {
            id: version.id,
            deleted: version.deleted,
            page: version.id / capacity,
        },
    }
}

fn outcome_matches(outcome: LookupOutcome, expected: Option<&Version>, capacity: usize) -> bool {
    outcome == outcome_for(expected, capacity)
}

struct Probe<'a> {
    index: &'a RouteIndex,
    pages: &'a PageStore,
    visible: &'a [usize],
    capacity: usize,
}

impl Probe<'_> {
    fn lookup(&self, query: Query, access: PageAccess, revoked: bool) -> LookupOutcome {
        lookup(self.index, self.pages, self.visible, query, access, revoked)
    }

    fn verify(
        &self,
        stats: &mut HistoryStats,
        query: Query,
        outcome: LookupOutcome,
        expected: Option<&Version>,
        skip_deleted: Option<&Version>,
    ) {
        stats.axis_lookups += 1;
        assert!(
            outcome_matches(outcome, expected, self.capacity),
            "route/read mismatch for {query:?}: {outcome:?} vs {expected:?}"
        );
        if matches!(outcome, LookupOutcome::Selected { .. }) {
            stats.selected_reads += 1;
        }
        if expected.is_some() {
            let missing = self.lookup(query, PageAccess::Missing, false);
            assert_eq!(missing, LookupOutcome::Missing);
            stats.missing_page_checks += 1;
            stats.missing_page_missing += 1;
            let denied = self.lookup(query, PageAccess::Denied, false);
            assert_eq!(denied, LookupOutcome::Denied);
            stats.denied_checks += 1;
            stats.denied_denied += 1;
            let empty_index = RouteIndex::build(&[], self.capacity);
            let false_negative = lookup(
                &empty_index,
                self.pages,
                self.visible,
                query,
                PageAccess::Present,
                false,
            );
            assert_eq!(false_negative, LookupOutcome::Absent);
            assert!(!outcome_matches(false_negative, expected, self.capacity));
            stats.false_negative_rejected += 1;
            if let Some(version) = expected
                && version.deleted
            {
                stats.deleted_winners += 1;
                let skipped = outcome_for(skip_deleted, self.capacity);
                assert!(!outcome_matches(skipped, expected, self.capacity));
                stats.resurrection_controls_rejected += 1;
                if skip_deleted.is_some_and(|old| !old.deleted && old.id != version.id) {
                    stats.resurrecting_older_live_controls += 1;
                }
            }
        }
        let revoked = self.lookup(query, PageAccess::Present, true);
        assert_eq!(revoked, LookupOutcome::Revoked);
        stats.revoked_checks += 1;
        stats.revoked_revoked += 1;
    }
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            capacity: 2,
            branches: vec![
                BranchSpec {
                    parent: None,
                    events: vec![
                        Event::Put { effective: 10 },
                        Event::Put { effective: 20 },
                        Event::Delete { effective: 20 },
                        Event::Put { effective: 15 },
                        Event::Restore { effective: 20 },
                        Event::LateCorrect { effective: 25 },
                    ],
                },
                BranchSpec {
                    parent: Some((0, 2)),
                    events: vec![
                        Event::Delete { effective: 20 },
                        Event::LateCorrect { effective: 20 },
                    ],
                },
            ],
        },
        Case {
            capacity: 2,
            branches: vec![BranchSpec {
                parent: None,
                events: vec![
                    Event::Put { effective: 10 },
                    Event::Put { effective: 20 },
                    Event::Delete { effective: 20 },
                    Event::Restore { effective: 20 },
                    Event::Delete { effective: 20 },
                ],
            }],
        },
        Case {
            capacity: 2,
            branches: vec![BranchSpec {
                parent: None,
                events: vec![
                    Event::Put { effective: 10 },
                    Event::Put { effective: 20 },
                    Event::Put { effective: 15 },
                    Event::LateCorrect { effective: 20 },
                ],
            }],
        },
    ]
}

pub fn validate() -> HistoryStats {
    let mut stats = HistoryStats {
        cases: 0,
        versions_created: 0,
        snapshots: 0,
        base_snapshots: 0,
        inherited_snapshots: 0,
        immutable_parent_checks: 0,
        lookup_pairs: 0,
        axis_lookups: 0,
        selected_reads: 0,
        agreements: 0,
        disagreements: 0,
        tie_lookups: 0,
        late_tie_lookups: 0,
        deleted_winners: 0,
        no_eligible: 0,
        deletes_seen: 0,
        restores_seen: 0,
        corrections_seen: 0,
        missing_page_checks: 0,
        missing_page_missing: 0,
        denied_checks: 0,
        denied_denied: 0,
        revoked_checks: 0,
        revoked_revoked: 0,
        false_negative_rejected: 0,
        resurrection_controls_rejected: 0,
        resurrecting_older_live_controls: 0,
        route_metadata_entries: 0,
        route_metadata_bits: 0,
    };
    for case in cases() {
        stats.cases += 1;
        for branch in &case.branches {
            for event in &branch.events {
                match event {
                    Event::Delete { .. } => stats.deletes_seen += 1,
                    Event::Restore { .. } => stats.restores_seen += 1,
                    Event::LateCorrect { .. } => stats.corrections_seen += 1,
                    Event::Put { .. } => {}
                }
            }
        }
        let mut all_snapshots: Vec<Vec<Vec<Version>>> = Vec::new();
        let mut next_id = 0usize;
        for branch in &case.branches {
            let parent_before = branch.parent.map(|(parent_branch, parent_pin)| {
                all_snapshots[parent_branch][parent_pin].clone()
            });
            let mut current = parent_before.clone().unwrap_or_default();
            let mut branch_snapshots = vec![current.clone()];
            for event in &branch.events {
                let (effective, deleted, operation) = match *event {
                    Event::Put { effective } => (effective, false, Operation::Put),
                    Event::Delete { effective } => (effective, true, Operation::Delete),
                    Event::Restore { effective } => (effective, false, Operation::Restore),
                    Event::LateCorrect { effective } => (effective, false, Operation::LateCorrect),
                };
                let predecessor = current.last().map(|version| version.id);
                current.push(Version {
                    id: next_id,
                    effective,
                    deleted,
                    predecessor,
                    operation,
                });
                assert_eq!(current.last().expect("appended").predecessor, predecessor);
                next_id += 1;
                branch_snapshots.push(current.clone());
            }
            if let (Some((parent_branch, parent_pin)), Some(before)) =
                (branch.parent, parent_before)
            {
                assert_eq!(all_snapshots[parent_branch][parent_pin], before);
                assert_eq!(branch_snapshots[0], before);
                stats.immutable_parent_checks += 1;
            }
            if branch.parent.is_some() {
                stats.inherited_snapshots += branch_snapshots.len() as u64;
            } else {
                stats.base_snapshots += branch_snapshots.len() as u64;
            }
            all_snapshots.push(branch_snapshots);
        }
        assert_eq!(
            next_id,
            case.branches.iter().map(|b| b.events.len()).sum::<usize>()
        );
        stats.versions_created += next_id as u64;

        let mut unique: BTreeMap<usize, Version> = BTreeMap::new();
        for branch_snapshots in &all_snapshots {
            for snapshot in branch_snapshots {
                for version in snapshot {
                    if let Some(previous) = unique.get(&version.id) {
                        assert_eq!(previous, version);
                    } else {
                        unique.insert(version.id, version.clone());
                    }
                }
            }
        }
        let versions: Vec<Version> = unique.into_values().collect();
        let pages = PageStore::from_versions(&versions, case.capacity);
        let max_effective = versions
            .iter()
            .map(|version| version.effective)
            .max()
            .unwrap_or(0);
        for branch_snapshots in &all_snapshots {
            for snapshot in branch_snapshots {
                stats.snapshots += 1;
                let index = RouteIndex::build(snapshot, case.capacity);
                stats.route_metadata_entries += index.entries() as u64;
                stats.route_metadata_bits += index.metadata_bits();
                let visible: Vec<usize> = snapshot.iter().map(|version| version.id).collect();
                let probe = Probe {
                    index: &index,
                    pages: &pages,
                    visible: &visible,
                    capacity: case.capacity,
                };
                for bound in 0..=max_effective + 1 {
                    stats.lookup_pairs += 1;
                    let recorded_outcome =
                        probe.lookup(Query::Recorded, PageAccess::Present, false);
                    let effective_outcome =
                        probe.lookup(Query::Effective(bound), PageAccess::Present, false);
                    let recorded_expected = scan_recorded(snapshot);
                    let effective_expected = scan_effective(snapshot, bound);
                    probe.verify(
                        &mut stats,
                        Query::Recorded,
                        recorded_outcome,
                        recorded_expected,
                        scan_recorded_skip_deleted(snapshot),
                    );
                    probe.verify(
                        &mut stats,
                        Query::Effective(bound),
                        effective_outcome,
                        effective_expected,
                        scan_effective_skip_deleted(snapshot, bound),
                    );
                    if let Some(winner) = effective_expected {
                        let tied = snapshot
                            .iter()
                            .filter(|version| version.effective == winner.effective)
                            .count();
                        if tied > 1 {
                            stats.tie_lookups += 1;
                            if snapshot.iter().any(|version| {
                                version.effective == winner.effective
                                    && version.operation == Operation::LateCorrect
                            }) {
                                stats.late_tie_lookups += 1;
                            }
                        }
                    } else {
                        stats.no_eligible += 1;
                    }
                    if let (Some(recorded), Some(effective)) =
                        (recorded_expected, effective_expected)
                    {
                        if recorded.id == effective.id {
                            stats.agreements += 1;
                        } else {
                            stats.disagreements += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(stats.cases, 3);
    assert_eq!(stats.versions_created, 17);
    assert_eq!(stats.deletes_seen, 4);
    assert_eq!(stats.restores_seen, 2);
    assert_eq!(stats.corrections_seen, 3);
    assert_eq!(stats.immutable_parent_checks, 1);
    assert!(stats.route_metadata_entries > 0);
    assert!(stats.route_metadata_bits > 0);
    assert_eq!(stats.missing_page_checks, stats.selected_reads);
    assert_eq!(stats.missing_page_missing, stats.missing_page_checks);
    assert_eq!(stats.denied_checks, stats.selected_reads);
    assert_eq!(stats.denied_denied, stats.denied_checks);
    assert_eq!(stats.revoked_checks, stats.axis_lookups);
    assert_eq!(stats.revoked_revoked, stats.revoked_checks);
    assert_eq!(stats.false_negative_rejected, stats.selected_reads);
    assert_eq!(stats.axis_lookups, stats.lookup_pairs * 2);
    assert!(stats.inherited_snapshots > 0);
    assert!(stats.agreements > 0);
    assert!(stats.disagreements > 0);
    assert!(stats.tie_lookups > 0);
    assert!(stats.late_tie_lookups > 0);
    assert!(stats.deleted_winners > 0);
    assert!(stats.no_eligible > 0);
    assert!(stats.resurrection_controls_rejected > 0);
    assert!(stats.resurrecting_older_live_controls > 0);
    stats
}
