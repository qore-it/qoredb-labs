//! Synthetic histories and fixture shapes shared by checks and damage probes.

use std::collections::BTreeSet;

use super::history::{Operation, Outcome, SnapshotPages, Version};

#[derive(Clone, Copy)]
pub(super) enum Event {
    Put { recorded: u64, effective: i64 },
    Delete { recorded: u64, effective: i64 },
    Restore { recorded: u64, effective: i64 },
    LateCorrect { recorded: u64, effective: i64 },
}

impl Event {
    pub(super) fn recorded(self) -> u64 {
        match self {
            Self::Put { recorded, .. }
            | Self::Delete { recorded, .. }
            | Self::Restore { recorded, .. }
            | Self::LateCorrect { recorded, .. } => recorded,
        }
    }
    pub(super) fn effective(self) -> i64 {
        match self {
            Self::Put { effective, .. }
            | Self::Delete { effective, .. }
            | Self::Restore { effective, .. }
            | Self::LateCorrect { effective, .. } => effective,
        }
    }
    pub(super) fn parts(self) -> (bool, Operation) {
        match self {
            Self::Put { .. } => (false, Operation::Put),
            Self::Delete { .. } => (true, Operation::Delete),
            Self::Restore { .. } => (false, Operation::Restore),
            Self::LateCorrect { .. } => (false, Operation::LateCorrect),
        }
    }
}

pub(super) struct BranchSpec {
    pub(super) parent: Option<(usize, usize)>,
    pub(super) events: Vec<Event>,
}

pub(super) struct Case {
    pub(super) key: u32,
    pub(super) branches: Vec<BranchSpec>,
}

fn deep_events() -> Vec<Event> {
    (0..34u64)
        .map(|i| {
            let recorded = 23 + i * 137;
            let effective = ((i * 7) % 13) as i64 - 6;
            match i % 7 {
                2 => Event::Delete {
                    recorded,
                    effective,
                },
                4 => Event::Restore {
                    recorded,
                    effective,
                },
                6 => Event::LateCorrect {
                    recorded,
                    effective: -4,
                },
                _ => Event::Put {
                    recorded,
                    effective,
                },
            }
        })
        .collect()
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case {
            key: 101,
            branches: vec![
                BranchSpec {
                    parent: None,
                    events: vec![
                        Event::Put {
                            recorded: 40,
                            effective: -20,
                        },
                        Event::Put {
                            recorded: 125,
                            effective: 0,
                        },
                        Event::Delete {
                            recorded: 260,
                            effective: 10,
                        },
                        Event::Put {
                            recorded: 410,
                            effective: 5,
                        },
                        Event::Restore {
                            recorded: 690,
                            effective: 10,
                        },
                        Event::LateCorrect {
                            recorded: 980,
                            effective: 10,
                        },
                        Event::Delete {
                            recorded: 1300,
                            effective: 15,
                        },
                        Event::Put {
                            recorded: 1800,
                            effective: 25,
                        },
                    ],
                },
                BranchSpec {
                    parent: Some((0, 2)),
                    events: vec![
                        Event::Delete {
                            recorded: 700,
                            effective: 20,
                        },
                        Event::LateCorrect {
                            recorded: 1100,
                            effective: 15,
                        },
                        Event::Restore {
                            recorded: 1600,
                            effective: 20,
                        },
                    ],
                },
            ],
        },
        Case {
            key: 102,
            branches: vec![BranchSpec {
                parent: None,
                events: vec![
                    Event::Put {
                        recorded: 10,
                        effective: 7,
                    },
                    Event::Put {
                        recorded: 50,
                        effective: -3,
                    },
                    Event::Delete {
                        recorded: 90,
                        effective: 7,
                    },
                    Event::Restore {
                        recorded: 140,
                        effective: 7,
                    },
                    Event::LateCorrect {
                        recorded: 220,
                        effective: 0,
                    },
                    Event::Delete {
                        recorded: 310,
                        effective: 15,
                    },
                    Event::Restore {
                        recorded: 500,
                        effective: 15,
                    },
                    Event::LateCorrect {
                        recorded: 777,
                        effective: 12,
                    },
                    Event::Put {
                        recorded: 1000,
                        effective: 30,
                    },
                ],
            }],
        },
        Case {
            key: 103,
            branches: vec![BranchSpec {
                parent: None,
                events: deep_events(),
            }],
        },
    ]
}

pub(super) struct Snapshot {
    pub(super) pages: SnapshotPages,
    pub(super) branch: usize,
    pub(super) index: usize,
    pub(super) fork_parent: bool,
}

#[derive(Default)]
pub struct HistoryStats {
    pub cases: u64,
    pub branches: u64,
    pub versions_created: u64,
    pub snapshots: u64,
    pub base_snapshots: u64,
    pub inherited_snapshots: u64,
    pub immutable_parent_checks: u64,
    pub sibling_divergence_checks: u64,
    pub lookup_pairs: u64,
    pub selected_reads: u64,
    pub live_winners: u64,
    pub absent_lookups: u64,
    pub deleted_winners: u64,
    pub tie_lookups: u64,
    pub late_tie_lookups: u64,
    pub pins_inside_history: u64,
    pub old_fork_lookups: u64,
    pub deletes_seen: u64,
    pub restores_seen: u64,
    pub corrections_seen: u64,
    pub nav_entries_built: u64,
    pub selector_entries_built: u64,
    pub nav_pages_built: u64,
    pub selector_pages_built: u64,
    pub multi_page_lookups: u64,
    pub damage_probes: u64,
    pub missing_nav_checks: u64,
    pub corrupted_nav_checks: u64,
    pub stale_nav_checks: u64,
    pub missing_selector_checks: u64,
    pub corrupted_selector_checks: u64,
    pub stale_selector_checks: u64,
    pub denied_nav_checks: u64,
    pub denied_selector_checks: u64,
    pub revoked_checks: u64,
    pub false_negative_rejected: u64,
    pub incomplete_nav_checks: u64,
    pub resurrection_controls_rejected: u64,
    pub resurrecting_older_live_controls: u64,
    pub reopen_checks: u64,
    pub move_checks: u64,
    pub later_append_checks: u64,
    pub append_stale_checks: u64,
    pub range_checks: u64,
    pub range_gap_empty_checks: u64,
    pub range_refused_checks: u64,
    pub range_missing_checks: u64,
    pub range_corrupted_checks: u64,
    pub range_incomplete_checks: u64,
}

pub(super) fn recorded_pins(versions: &[Version]) -> Vec<u64> {
    let mut pins = BTreeSet::new();
    pins.insert(0);
    let mut previous = 0;
    for version in versions {
        pins.insert(version.recorded.saturating_sub(1));
        pins.insert(version.recorded);
        pins.insert(version.recorded + 1);
        if version.recorded > previous + 2 {
            pins.insert((previous + version.recorded) / 2);
        }
        previous = version.recorded;
    }
    pins.insert(previous + 50);
    pins.into_iter().collect()
}

pub(super) fn effective_bounds(versions: &[Version]) -> Vec<i64> {
    let mut bounds = BTreeSet::new();
    let mut previous = None;
    for version in versions {
        bounds.insert(version.effective - 1);
        bounds.insert(version.effective);
        bounds.insert(version.effective + 1);
        if let Some(prev) = previous {
            bounds.insert((prev + version.effective) / 2);
        }
        previous = Some(version.effective);
    }
    let lo = versions.iter().map(|v| v.effective).min().unwrap_or(0);
    let hi = versions.iter().map(|v| v.effective).max().unwrap_or(0);
    bounds.insert(lo - 2);
    bounds.insert(hi + 2);
    bounds.into_iter().collect()
}

pub(super) fn expected_outcome(pages: &SnapshotPages, version: Option<&Version>) -> Outcome {
    let Some(version) = version else {
        return Outcome::Absent;
    };
    let rank = pages
        .versions
        .iter()
        .position(|item| item.id == version.id)
        .expect("winner in snapshot");
    Outcome::Selected {
        version_id: version.id,
        recorded: version.recorded,
        effective: version.effective,
        deleted: version.deleted,
        selector_page: (rank / 6) as u32,
    }
}
