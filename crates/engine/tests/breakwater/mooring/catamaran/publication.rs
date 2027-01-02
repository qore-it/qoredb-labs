//! Catamaran publication trace, fold credits and paired-lane overlap.
use super::super::super::contention::Timeline;
use super::super::convoy::model;
use super::super::{fairway, protocol};
use super::number;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::Path};

const HORIZON_NS: u64 = fairway::OFFERS * model::PERIOD_NS;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Publication {
    pub folds: Vec<u64>,
    pub rounds: Vec<[[u64; 4]; 2]>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub(super) struct FoldCheck {
    pub folds: u64,
    pub applied_in_window: u64,
    pub peak_debt: u64,
    pub last_ns: u64,
}

impl FoldCheck {
    pub(super) fn met(&self) -> bool {
        self.applied_in_window == fairway::OFFERS - 2
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub(super) struct RoundStats {
    pub rounds: usize,
    pub write_sum_ns: u64,
    pub write_overlap_rounds: u64,
    pub write_overlap_ns: u64,
    pub sync_sum_ns: u64,
    pub sync_overlap_rounds: u64,
    pub sync_overlap_ns: u64,
    pub sync_wait_union_ns: u64,
    pub check_sum_ns: u64,
    pub queue_sum_ns: u64,
    pub queue_max_ns: u64,
    pub last_checked_ns: u64,
}

impl RoundStats {
    pub(super) fn true_overlap(&self) -> bool {
        self.write_overlap_rounds > 0 && self.write_overlap_ns > 0
    }

    pub(super) fn sync_overlap(&self) -> bool {
        self.sync_overlap_rounds > 0
            && self.sync_overlap_ns > 0
            && self.sync_wait_union_ns < self.sync_sum_ns
    }
}

pub(super) struct PublicationStats {
    pub folds: FoldCheck,
    pub rounds: RoundStats,
}

fn group_of(position: u64) -> u64 {
    let block = (position - 1) / 8;
    let offset = (position - 1) % 8;
    let slot = match offset {
        0..=3 => 0,
        4 => 1,
        5..=6 => 2,
        7 => 3,
        _ => unreachable!(),
    };
    block * 4 + slot
}

pub(super) fn check_fold_shape(folds: &[u64]) -> Result<(), &'static str> {
    if folds.len() as u64 != fairway::OFFERS - 2 {
        return Err("fold count");
    }
    let mut previous_group = None;
    let mut previous_time = 0;
    for (index, &time) in folds.iter().enumerate() {
        let position = index as u64 + 1;
        let group = group_of(position);
        if previous_group == Some(group) {
            if time != previous_time {
                return Err("fold instants differ within group");
            }
        } else {
            if let Some(old) = previous_group
                && group <= old
            {
                return Err("fold ordinal order");
            }
            if index > 0 && time < previous_time {
                return Err("fold credit order");
            }
            previous_group = Some(group);
            previous_time = time;
        }
    }
    Ok(())
}

pub(super) fn check_folds(folds: &[u64], groups: &[[u64; 3]]) -> Result<FoldCheck, &'static str> {
    check_fold_shape(folds)?;
    if groups.len() as u64 != fairway::OFFERS / 8 * 4 {
        return Err("fold group count");
    }
    let applied_in_window = folds.iter().filter(|&&t| t <= HORIZON_NS).count() as u64;
    let mut peak_debt = 0;
    for (index, group) in groups.iter().enumerate() {
        let width = model::WIDTHS[index % 4];
        let issue = group[1];
        let folded = folds.partition_point(|&t| t <= issue) as u64;
        let last_offer = group[0]
            .checked_add(width - 1)
            .ok_or("fold offer overflow")?;
        if folded >= group[0]
            || folds
                .get((group[0] - 1) as usize)
                .is_some_and(|&t| t < group[2])
        {
            return Err("fold before admission");
        }
        peak_debt = peak_debt.max(last_offer - folded);
    }
    Ok(FoldCheck {
        folds: folds.len() as u64,
        applied_in_window,
        peak_debt,
        last_ns: *folds.last().unwrap(),
    })
}

fn union_len(intervals: &mut [(u64, u64)]) -> u64 {
    if intervals.is_empty() {
        return 0;
    }
    intervals.sort_unstable();
    let (mut start, mut end) = intervals[0];
    let mut total = 0;
    for &(from, to) in &intervals[1..] {
        if from > end {
            total += end - start;
            start = from;
            end = to;
        } else if to > end {
            end = to;
        }
    }
    total + end - start
}

pub(super) fn check_rounds(
    rounds: &[[[u64; 4]; 2]],
    variant: &str,
    extra_switch: bool,
    groups: &[[u64; 3]],
    switch_ns: u64,
) -> Result<RoundStats, &'static str> {
    if variant == "Serial" {
        if !rounds.is_empty() {
            return Err("serial publication rounds");
        }
        return Ok(RoundStats::default());
    }
    if variant != "Twin" {
        return Err("publication variant");
    }
    if groups.is_empty() {
        return Err("publication groups");
    }
    let expected_rounds = groups.len() + usize::from(extra_switch);
    if rounds.len() != expected_rounds {
        return Err("publication round count");
    }
    let mut stats = RoundStats {
        rounds: rounds.len(),
        ..Default::default()
    };
    let mut syncs = Vec::with_capacity(rounds.len() * 2);
    for (index, round) in rounds.iter().enumerate() {
        let extra = index == groups.len();
        let (issue, limit) = if extra {
            (groups.last().unwrap()[2], switch_ns)
        } else {
            (groups[index][1], groups[index][2])
        };
        let mut checked_max = 0;
        for &[before_write, before_sync, after_sync, checked] in round {
            if before_write > before_sync || before_sync > after_sync || after_sync > checked {
                return Err("publication lane order");
            }
            if before_write < issue {
                return Err("publication before issue");
            }
            if checked > limit {
                return Err("publication after release");
            }
            checked_max = checked_max.max(checked);
            stats.write_sum_ns += before_sync - before_write;
            stats.sync_sum_ns += after_sync - before_sync;
            stats.check_sum_ns += checked - after_sync;
            if after_sync > before_sync {
                syncs.push((before_sync, after_sync));
            }
        }
        let [first, second] = *round;
        let write_overlap = first[1]
            .min(second[1])
            .saturating_sub(first[0].max(second[0]));
        if write_overlap > 0 {
            stats.write_overlap_rounds += 1;
            stats.write_overlap_ns += write_overlap;
        }
        let sync_overlap = first[2]
            .min(second[2])
            .saturating_sub(first[1].max(second[1]));
        if sync_overlap > 0 {
            stats.sync_overlap_rounds += 1;
            stats.sync_overlap_ns += sync_overlap;
        }
        let queue = first[0].min(second[0]).saturating_sub(issue);
        stats.queue_sum_ns += queue;
        stats.queue_max_ns = stats.queue_max_ns.max(queue);
        stats.last_checked_ns = stats.last_checked_ns.max(checked_max);
    }
    stats.sync_wait_union_ns = union_len(&mut syncs);
    Ok(stats)
}

pub(super) fn verify(
    arm: &Path,
    row: &Value,
    timeline: &Timeline,
    variant: &str,
    extra_switch: bool,
) -> PublicationStats {
    let path = arm.join("publication.json");
    let metadata = path.symlink_metadata().unwrap();
    assert!(metadata.is_file() && (1..=16 << 20).contains(&metadata.len()));
    let bytes = fs::read(&path).unwrap();
    assert_eq!(row["publication_sha256"], protocol(&bytes));
    let trace: Publication = serde_json::from_slice(&bytes).unwrap();
    let groups = &timeline.groups;
    // Service starts before any capacity wait. Admission is no later
    // than the first source operation, which follows that wait.
    let mut admissions = groups.clone();
    for (i, g) in admissions.iter_mut().enumerate() {
        let first = (i / 4) * 5 + [0, 1, 2, 4][i % 4];
        g[1] = timeline.sources[first][0];
    }
    let folds = check_folds(&trace.folds, &admissions).expect("catamaran publication folds");
    let clock = &row["clock"];
    assert_eq!(number(clock, "folds"), folds.folds);
    assert_eq!(number(clock, "applied"), folds.applied_in_window);
    assert_eq!(
        number(clock, "applied_late"),
        folds.folds - folds.applied_in_window
    );
    assert!(folds.peak_debt <= number(clock, "peak_debt_bound"));
    let switch_ns = number(row, "switch_ns");
    let rounds = check_rounds(&trace.rounds, variant, extra_switch, groups, switch_ns)
        .expect("catamaran publication rounds");
    if variant == "Twin" {
        let mut syncs = vec![];
        for (i, pair) in trace.rounds.iter().take(groups.len()).enumerate() {
            let last = (i / 4) * 5 + [0, 1, 3, 4][i % 4];
            for &[write, start, end, _] in pair {
                assert!(timeline.sources[last][1] <= write);
                syncs.push((start, end));
            }
        }
        assert_eq!(union_len(&mut syncs) / 1000, number(clock, "file_sync_us"));
        assert_eq!(number(clock, "dir_sync_us"), 0);
    }
    PublicationStats { folds, rounds }
}
