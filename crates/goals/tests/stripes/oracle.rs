//! Independent scalar oracle for masks, verdicts, application and recovery.

use super::history::{Cell, Decision, Edit, Error, Request, Select, Verdict};
use super::masks::{FullAnalysis, PairAnalysis};
use super::model::SITES;
pub use super::state_oracle::{application_order, recovery};
use std::collections::BTreeSet;

fn bit(bits_value: u32, site: usize, stripe: usize, stripes: usize) -> bool {
    let place = site * stripes + stripe;
    ((bits_value >> place) & 1) == 1
}

pub fn full(bits_value: u32, stripes: usize) -> FullAnalysis {
    let rows = (0..SITES)
        .map(|site| {
            (0..stripes)
                .map(|stripe| bit(bits_value, site, stripe, stripes))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut nonempty = 0usize;
    let mut quorum_count = 0usize;
    let mut fragment_union = true;
    for stripe in 0..stripes {
        let count = rows.iter().filter(|row| row[stripe]).count();
        if count > 0 {
            nonempty += 1;
        } else {
            fragment_union = false;
        }
        if count >= 2 {
            quorum_count += 1;
        }
    }
    let mut complete_sites = 0u8;
    let mut complete_voters = 0usize;
    for (site, row) in rows.iter().enumerate() {
        if row.iter().all(|&value| value) {
            complete_sites |= 1 << site;
            complete_voters += 1;
        }
    }
    let all_stripe_quorums = quorum_count == stripes;
    FullAnalysis {
        stripes,
        nonempty,
        all_stripe_quorums,
        stripe_quorum_count: quorum_count,
        fragment_union,
        committed_union: all_stripe_quorums,
        complete_sites,
        complete_voters,
        quorum_without_two_voters: all_stripe_quorums && complete_voters < 2,
        union_without_full_site: fragment_union && complete_voters == 0,
    }
}

pub fn pair(bits_value: u32, stripes: usize, lost: usize) -> PairAnalysis {
    let mut complete = 0u8;
    let mut complete_voters = 0usize;
    for site in 0..SITES {
        if site == lost {
            continue;
        }
        if (0..stripes).all(|stripe| bit(bits_value, site, stripe, stripes)) {
            complete |= 1 << site;
            complete_voters += 1;
        }
    }
    let survivors = (0..SITES).filter(|&site| site != lost).collect::<Vec<_>>();
    let mut survivor_union = true;
    let mut survivor_quorum = true;
    for stripe in 0..stripes {
        let present = survivors
            .iter()
            .filter(|&&site| bit(bits_value, site, stripe, stripes))
            .count();
        if present == 0 {
            survivor_union = false;
        }
        if present < survivors.len() {
            survivor_quorum = false;
        }
    }
    let base = full(bits_value, stripes);
    PairAnalysis {
        lost,
        complete_survivors: complete,
        complete_voters,
        survivor_union,
        survivor_quorum,
        union_without_full_site: survivor_union && complete_voters == 0,
        original_all_quorum: base.all_stripe_quorums,
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    pub sequence: u64,
    pub ordinal: u16,
    pub branch: u32,
    pub key: String,
    pub time: i64,
    pub edit: Edit,
}

pub fn seed() -> Vec<Event> {
    vec![
        Event {
            sequence: 1,
            ordinal: 0,
            branch: 0,
            key: "inventory/stock".into(),
            time: 1,
            edit: Edit::Put("available=1".into()),
        },
        Event {
            sequence: 1,
            ordinal: 1,
            branch: 0,
            key: "payment/ledger".into(),
            time: 1,
            edit: Edit::Put("clear".into()),
        },
    ]
}

fn selected(events: &[Event], branch: u32, key: &str, select: Select) -> Cell {
    let mut winner: Option<&Event> = None;
    for event in events {
        if event.branch != branch || event.key != key {
            continue;
        }
        let eligible = match select {
            Select::Latest => true,
            Select::Effective(at) => event.time <= at,
        };
        if !eligible {
            continue;
        }
        let keep = match (select, winner) {
            (_, None) => true,
            (Select::Latest, Some(old)) => {
                (event.sequence, event.ordinal) > (old.sequence, old.ordinal)
            }
            (Select::Effective(_), Some(old)) => {
                (event.time, event.sequence, event.ordinal) > (old.time, old.sequence, old.ordinal)
            }
        };
        if keep {
            winner = Some(event);
        }
    }
    match winner {
        None => Cell::Absent,
        Some(Event {
            sequence,
            ordinal,
            time,
            edit: Edit::Put(text),
            ..
        }) => Cell::Present {
            id: super::history::VersionId {
                sequence: *sequence,
                ordinal: *ordinal,
            },
            time: *time,
            text: text.clone(),
        },
        Some(Event {
            sequence,
            ordinal,
            time,
            edit: Edit::Delete,
            ..
        }) => Cell::Deleted {
            id: super::history::VersionId {
                sequence: *sequence,
                ordinal: *ordinal,
            },
            time: *time,
        },
    }
}

fn range(
    events: &[Event],
    branch: u32,
    start: &str,
    end: &str,
    select: Select,
) -> Vec<(String, Cell)> {
    let keys = events
        .iter()
        .filter(|event| {
            event.branch == branch && event.key.as_str() >= start && event.key.as_str() < end
        })
        .map(|event| event.key.clone())
        .collect::<BTreeSet<_>>();
    keys.into_iter()
        .map(|key| {
            let cell = selected(events, branch, &key, select);
            (key, cell)
        })
        .collect()
}

/// Recompute all fresh decisions from the immutable event log.
pub fn verdicts(
    events: &[Event],
    head_before: u64,
    policy_before: u64,
    requests: &[Request],
) -> Result<Vec<Decision>, Error> {
    let mut log = events.to_vec();
    let mut decisions = Vec::new();
    for (offset, request) in requests.iter().enumerate() {
        if request.id == 0 || request.writes.len() > 4 {
            return Err(Error::Invalid);
        }
        let sequence = head_before + offset as u64 + 1;
        let branch = request.base.branch;
        if request.base.policy != policy_before {
            decisions.push(Decision {
                verdict: Verdict::Policy,
                receipt: super::history::Receipt {
                    sequence,
                    events: 0,
                },
            });
            continue;
        }
        let conflict = request
            .points
            .iter()
            .any(|point| selected(&log, branch, &point.key, point.select) != point.observed)
            || request.ranges.iter().any(|range_read| {
                range(
                    &log,
                    branch,
                    &range_read.start,
                    &range_read.end,
                    range_read.select,
                ) != range_read.observed
            });
        if conflict {
            decisions.push(Decision {
                verdict: Verdict::Conflict,
                receipt: super::history::Receipt {
                    sequence,
                    events: 0,
                },
            });
            continue;
        }
        let exists = request.unique.iter().any(|key| {
            log.iter()
                .any(|event| event.branch == branch && event.key == *key)
        });
        if exists {
            decisions.push(Decision {
                verdict: Verdict::Exists,
                receipt: super::history::Receipt {
                    sequence,
                    events: 0,
                },
            });
            continue;
        }
        if request.writes.is_empty() {
            decisions.push(Decision {
                verdict: Verdict::ReadOnly,
                receipt: super::history::Receipt {
                    sequence,
                    events: 0,
                },
            });
            continue;
        }
        for (ordinal, write) in request.writes.iter().enumerate() {
            log.push(Event {
                sequence,
                ordinal: ordinal as u16,
                branch,
                key: write.key.clone(),
                time: write.time,
                edit: write.edit.clone(),
            });
        }
        decisions.push(Decision {
            verdict: Verdict::Committed,
            receipt: super::history::Receipt {
                sequence,
                events: request.writes.len() as u16,
            },
        });
    }
    Ok(decisions)
}
