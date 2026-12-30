//! Exhaustive rank-transition BFS with occupancy dedup and witnesses.

use super::model::{Direction, Kind, Occupancy, occ_step, spacing_ok};
use super::scope::Scope;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub struct LevelStat {
    pub n: usize,
    pub states: u64,
    pub max_leaves: usize,
}

pub struct GridReport {
    pub b: usize,
    pub d: usize,
    pub cap: usize,
    pub levels: Vec<LevelStat>,
    pub states: u64,
    pub rank_transitions: u64,
    pub permutation_checks: u64,
    pub member_checks: u64,
    pub gap_checks: u64,
    pub unsorted_states: u64,
    pub first_partial_states: u64,
    pub last_partial_states: u64,
    pub both_ends_partial_states: u64,
    pub pass_carry: u64,
    pub pass_birth: u64,
    pub free_rooms: u64,
    pub left_carries: u64,
    pub right_carries: u64,
    pub ties: u64,
    pub births: u64,
    pub pass_incoming: u64,
    pub max_changed_slots: usize,
    pub max_carry_changed_slots: usize,
    pub max_birth_changed_slots: usize,
    pub max_crossed_cuts: usize,
    pub max_births_path: u32,
    pub earliest: BTreeMap<usize, usize>,
    pub witnesses: Value,
}

fn witness(
    n: usize,
    occ: &Occupancy,
    rank: usize,
    out_kind: &Kind,
    target: usize,
    extra: Value,
) -> Value {
    let mut value = json!({
        "n": n, "occ": occ, "rank": rank, "target": target,
        "kind": format!("{out_kind:?}")
    });
    if let (Some(obj), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
        for (key, val) in extra {
            obj.insert(key.clone(), val.clone());
        }
    }
    value
}

pub fn run_grid(b: usize, d: usize, cap: usize) -> GridReport {
    let mut current: BTreeMap<Occupancy, Scope> = BTreeMap::new();
    let mut births_best: BTreeMap<Occupancy, u32> = BTreeMap::new();
    current.insert(Vec::new(), Scope::new(b, d));
    births_best.insert(Vec::new(), 0);
    let mut report = GridReport {
        b,
        d,
        cap,
        levels: Vec::new(),
        states: 0,
        rank_transitions: 0,
        permutation_checks: 0,
        member_checks: 0,
        gap_checks: 0,
        unsorted_states: 0,
        first_partial_states: 0,
        last_partial_states: 0,
        both_ends_partial_states: 0,
        pass_carry: 0,
        pass_birth: 0,
        free_rooms: 0,
        left_carries: 0,
        right_carries: 0,
        ties: 0,
        births: 0,
        pass_incoming: 0,
        max_changed_slots: 0,
        max_carry_changed_slots: 0,
        max_birth_changed_slots: 0,
        max_crossed_cuts: 0,
        max_births_path: 0,
        earliest: BTreeMap::new(),
        witnesses: json!({}),
    };
    let mut witness_left = None;
    let mut witness_right = None;
    let mut witness_tie = None;
    let mut witness_birth = None;
    let mut witness_pass_carry = None;
    let mut witness_pass_birth = None;
    for n in 0..=cap {
        let state_count = current.len() as u64;
        report.states += state_count;
        let max_leaves = current.keys().map(Vec::len).max().unwrap_or(0);
        report.levels.push(LevelStat {
            n,
            states: state_count,
            max_leaves,
        });
        for occ in current.keys() {
            report.earliest.entry(occ.len()).or_insert(n);
            let first = occ.first().is_some_and(|count| usize::from(*count) < b);
            assert!(occ.len() <= 1 || !first);
            let last = occ.last().is_some_and(|count| usize::from(*count) < b);
            report.first_partial_states += u64::from(first);
            report.last_partial_states += u64::from(last);
            report.both_ends_partial_states += u64::from(first && last);
        }
        report.max_births_path = report
            .max_births_path
            .max(births_best.values().copied().max().unwrap_or(0));
        if n == cap {
            break;
        }
        let mut next: BTreeMap<Occupancy, Scope> = BTreeMap::new();
        let mut next_births: BTreeMap<Occupancy, u32> = BTreeMap::new();
        for (occ, scope) in &current {
            let (members, gaps) = scope.check_state();
            report.member_checks += members;
            report.gap_checks += gaps;
            if scope.unsorted_slots() {
                report.unsorted_states += 1;
            }
            let mut mirrored = scope.clone();
            mirrored.reverse_slots();
            let leaves = occ.len();
            let mut actual_targets = BTreeSet::new();
            let mut actual_next = BTreeSet::new();
            let mut independent = BTreeSet::new();
            if leaves == 0 {
                independent.insert(occ_step(occ, 0, b, d).0);
            } else {
                for target in 0..leaves {
                    independent.insert(occ_step(occ, target, b, d).0);
                }
            }
            for rank in 0..=n {
                let target = if leaves == 0 {
                    0
                } else {
                    scope.route_gap_old(rank)
                };
                actual_targets.insert(target);
                let mut trial = scope.clone();
                let out = trial.insert_rank(rank);
                let mut mirror_trial = mirrored.clone();
                let mirror_out = mirror_trial.insert_rank(rank);
                assert_eq!(out, mirror_out, "physical slot order invariance");
                report.permutation_checks += 1;
                let (expected_occ, expected_kind) = occ_step(occ, target, b, d);
                assert_eq!(out.new_occ, expected_occ, "occupancy transition");
                assert!(
                    out.kind.matches(&expected_kind),
                    "transition kind {:?} vs {:?}",
                    out.kind,
                    expected_kind
                );
                actual_next.insert(out.new_occ.clone());
                report.rank_transitions += 1;
                report.max_changed_slots = report.max_changed_slots.max(out.changed_slots);
                report.max_crossed_cuts = report.max_crossed_cuts.max(out.crossed_cuts);
                let birth_inc = match out.kind {
                    Kind::First => 0,
                    Kind::FreeRoom => {
                        report.free_rooms += 1;
                        0
                    }
                    Kind::Carry {
                        direction,
                        distance,
                        dest,
                        tie,
                        pass_incoming,
                    } => {
                        report.max_carry_changed_slots =
                            report.max_carry_changed_slots.max(out.changed_slots);
                        if direction == Direction::Left {
                            report.left_carries += 1;
                            if witness_left.is_none() {
                                witness_left = Some(witness(
                                    n,
                                    occ,
                                    rank,
                                    &out.kind,
                                    out.target,
                                    json!({"dest": dest, "distance": distance,
                                        "changed_slots": out.changed_slots,
                                        "crossed_cuts": out.crossed_cuts}),
                                ));
                            }
                        } else {
                            report.right_carries += 1;
                            if witness_right.is_none() {
                                witness_right = Some(witness(
                                    n,
                                    occ,
                                    rank,
                                    &out.kind,
                                    out.target,
                                    json!({"dest": dest, "distance": distance,
                                        "changed_slots": out.changed_slots,
                                        "crossed_cuts": out.crossed_cuts}),
                                ));
                            }
                        }
                        if tie {
                            report.ties += 1;
                            if witness_tie.is_none() {
                                witness_tie = Some(witness(
                                    n,
                                    occ,
                                    rank,
                                    &out.kind,
                                    out.target,
                                    json!({"left": out.target - distance,
                                        "right": dest, "chosen": dest,
                                        "changed_slots": out.changed_slots}),
                                ));
                            }
                        }
                        if pass_incoming {
                            report.pass_incoming += 1;
                            report.pass_carry += 1;
                            if witness_pass_carry.is_none() {
                                witness_pass_carry = Some(witness(
                                    n,
                                    occ,
                                    rank,
                                    &out.kind,
                                    out.target,
                                    json!({"dest": dest, "distance": distance,
                                        "changed_slots": out.changed_slots}),
                                ));
                            }
                        }
                        0
                    }
                    Kind::Birth { pass_incoming } => {
                        report.max_birth_changed_slots =
                            report.max_birth_changed_slots.max(out.changed_slots);
                        report.births += 1;
                        if pass_incoming {
                            report.pass_incoming += 1;
                            report.pass_birth += 1;
                            if witness_pass_birth.is_none() {
                                witness_pass_birth = Some(witness(
                                    n,
                                    occ,
                                    rank,
                                    &out.kind,
                                    out.target,
                                    json!({"dest": out.target + 1,
                                        "changed_slots": out.changed_slots}),
                                ));
                            }
                        }
                        if witness_birth.is_none() {
                            witness_birth = Some(witness(
                                n,
                                occ,
                                rank,
                                &out.kind,
                                out.target,
                                json!({"new_occ": out.new_occ,
                                    "changed_slots": out.changed_slots}),
                            ));
                        }
                        1
                    }
                };
                let prior = births_best.get(occ).copied().unwrap_or(0);
                let entry = next_births.entry(out.new_occ.clone()).or_insert(0);
                *entry = (*entry).max(prior + birth_inc);
                next.entry(out.new_occ).or_insert(trial);
            }
            if leaves > 0 {
                assert_eq!(actual_targets.len(), leaves, "rank targets cover leaves");
                for target in 0..leaves {
                    assert!(actual_targets.contains(&target));
                }
            }
            assert_eq!(actual_next, independent, "rank vs occupancy next states");
        }
        report.max_births_path = report
            .max_births_path
            .max(next_births.values().copied().max().unwrap_or(0));
        current = next;
        births_best = next_births;
    }
    report.witnesses = json!({
        "left_carry": witness_left,
        "right_carry": witness_right,
        "tie_right": witness_tie,
        "birth": witness_birth,
        "pass_incoming_carry": witness_pass_carry,
        "pass_incoming_birth": witness_pass_birth
    });
    report
}

pub fn counterexample() -> Value {
    let mut scope = Scope::new(2, 1);
    for rank in [0usize, 1, 2] {
        scope.insert_rank(rank);
    }
    assert_eq!(scope.occupancy(), vec![2, 1]);
    let before = scope.occupancy();
    let out = scope.insert_rank(1);
    assert_eq!(out.target, 0);
    assert!(matches!(
        out.kind,
        Kind::Carry {
            direction: Direction::Right,
            distance: 1,
            dest: 1,
            ..
        }
    ));
    assert_eq!(out.new_occ, vec![2, 2]);
    let ignored = vec![2u8, 1, 1];
    let ignored_partials: Vec<usize> = ignored
        .iter()
        .enumerate()
        .filter_map(|(idx, count)| if *count < 2 { Some(idx) } else { None })
        .collect();
    let ignored_gap = ignored_partials[1] - ignored_partials[0] - 1;
    assert!(!spacing_ok(&ignored, 2, 1));
    json!({
        "b": 2, "d": 1, "insertions": 4,
        "state_before": before, "target": 0,
        "available_partial": 1, "distance": 1,
        "correct_rule": {"kind": "carry right to available vacancy",
            "occ": out.new_occ, "changed_slots": out.changed_slots,
            "crossed_cuts": out.crossed_cuts},
        "ignored_vacancy_birth": {"occ": ignored,
            "partial_indices": ignored_partials,
            "full_leaves_between_partials": ignored_gap,
            "violates_spacing": ignored_gap < 1,
            "extra_pages_over_correct": 1},
        "key_rank_inserted": 1,
        "reachable": true
    })
}
