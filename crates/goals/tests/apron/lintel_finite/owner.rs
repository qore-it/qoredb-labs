//! Per-owner construction: short seeds, descending openings, next-week carries.

use super::model::{Direction, Kind, Outcome, Owner, full, suffix_of};
use std::collections::BTreeSet;

pub(super) const B: usize = 3;
pub(super) const D: usize = 1;
const SEED0: [u128; 3] = [1000, 1100, 1200];
const SECOND_LEAF_MIN: [u128; 2] = [1300, 1350];
const SEED1_TAIL: [u128; 2] = [1500, 1600];
const OPEN_RIGHT_MIN: [u128; 2] = [1700, 1750];
const OPEN_LEFT_MIN: [u128; 2] = [1250, 1275];
// Next-week fresh names for the rightmost singleton, then the last-created one.
const CARRY_RIGHT_FRESH: [u128; 2] = [1400, 1450];
const CARRY_LEFT_FRESH: [u128; 2] = [1030, 1060];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Event {
    SecondLeaf,
    OpenRight,
    OpenLeft,
}

impl Event {
    pub(super) fn name(self) -> &'static str {
        match self {
            Event::SecondLeaf => "second_full_leaf_minimum",
            Event::OpenRight => "right_singleton_opening",
            Event::OpenLeft => "left_singleton_opening",
        }
    }

    fn choices(self) -> [u128; 2] {
        match self {
            Event::SecondLeaf => SECOND_LEAF_MIN,
            Event::OpenRight => OPEN_RIGHT_MIN,
            Event::OpenLeft => OPEN_LEFT_MIN,
        }
    }

    fn final_index(self, openings: usize) -> usize {
        match (openings, self) {
            (2, Event::SecondLeaf) => 2,
            (2, Event::OpenRight) => 3,
            (2, Event::OpenLeft) => 1,
            (1, Event::SecondLeaf) => 1,
            (1, Event::OpenRight) => 2,
            _ => panic!("event not present for opening count"),
        }
    }
}

#[derive(Clone)]
pub(super) struct OwnerSpec {
    pub(super) scope: u32,
    pub(super) prefix: u32,
    pub(super) openings: usize,
}

pub(super) struct Built {
    pub(super) owner: Owner,
    pub(super) issued: Vec<(Event, u128)>,
    pub(super) cuts: Vec<u128>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct CarryStep {
    pub(super) target: usize,
    pub(super) dest: usize,
    pub(super) tie: bool,
    pub(super) changed_slots: usize,
    pub(super) crossed_cuts: usize,
    pub(super) displaced: Vec<u128>,
}

pub(super) fn owner_events(openings: usize) -> Vec<Event> {
    let mut events = vec![Event::SecondLeaf, Event::OpenRight];
    if openings >= 2 {
        events.push(Event::OpenLeft);
    }
    events
}

pub(super) fn check_coordinates() {
    assert!(SEED0.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(SECOND_LEAF_MIN[1] < SEED1_TAIL[0]);
    assert!(SEED0[2] < OPEN_LEFT_MIN[0] && OPEN_LEFT_MIN[1] < SECOND_LEAF_MIN[0]);
    assert!(SEED1_TAIL[1] < OPEN_RIGHT_MIN[0]);
    assert!(SECOND_LEAF_MIN[1] < CARRY_RIGHT_FRESH[0]);
    assert!(CARRY_RIGHT_FRESH[1] < SEED1_TAIL[0]);
    assert!(SEED0[0] < CARRY_LEFT_FRESH[0] && CARRY_LEFT_FRESH[1] < SEED0[1]);
    let mut unique = BTreeSet::new();
    for choices in [SECOND_LEAF_MIN, OPEN_RIGHT_MIN, OPEN_LEFT_MIN] {
        assert!(choices[0] < choices[1]);
        unique.extend(choices);
    }
    assert_eq!(unique.len(), 6, "independent choice values");
    assert!(unique.is_disjoint(&BTreeSet::from([SEED0[0], SEED0[1], SEED0[2]])));
    assert!(unique.is_disjoint(&BTreeSet::from([SEED1_TAIL[0], SEED1_TAIL[1]])));
}

fn choose(choices: [u128; 2], mask: u64, bit: usize) -> u128 {
    choices[((mask >> bit) & 1) as usize]
}

pub(super) fn build_owner(spec: &OwnerSpec, bits: &[(Event, usize)], mask: u64) -> Built {
    let value = |event: Event| {
        let bit = bits
            .iter()
            .find(|(candidate, _)| *candidate == event)
            .expect("event bit")
            .1;
        choose(event.choices(), mask, bit)
    };
    let second_min = value(Event::SecondLeaf);
    let open_right = value(Event::OpenRight);
    let open_left = (spec.openings >= 2).then(|| value(Event::OpenLeft));
    let mut owner = Owner::new(spec.prefix, B, D);
    for (idx, suffix) in SEED0.into_iter().enumerate() {
        let out = owner.insert(full(spec.prefix, suffix));
        assert_eq!(out.target, 0);
        if idx == 0 {
            assert_eq!(out.kind, Kind::First);
        } else {
            assert_eq!(out.kind, Kind::FreeRoom);
        }
        assert_eq!((out.changed_slots, out.crossed_cuts), (1, 0));
    }
    let out = owner.insert(full(spec.prefix, second_min));
    assert_eq!(out.target, 0);
    assert_eq!(
        out.kind,
        Kind::Birth {
            pass_incoming: true
        }
    );
    assert_eq!((out.changed_slots, out.crossed_cuts), (1, 1));
    for suffix in SEED1_TAIL {
        let out = owner.insert(full(spec.prefix, suffix));
        assert_eq!(out.kind, Kind::FreeRoom);
        assert_eq!(out.target, 1);
        assert_eq!((out.changed_slots, out.crossed_cuts), (1, 0));
    }
    let mut issued = vec![(Event::SecondLeaf, second_min)];
    let out = owner.insert(full(spec.prefix, open_right));
    assert_eq!(out.target, 1);
    assert_eq!(
        out.kind,
        Kind::Birth {
            pass_incoming: true
        }
    );
    assert_eq!((out.changed_slots, out.crossed_cuts), (1, 1));
    issued.push((Event::OpenRight, open_right));
    if let Some(open_left) = open_left {
        let out = owner.insert(full(spec.prefix, open_left));
        assert_eq!(out.target, 0);
        assert_eq!(
            out.kind,
            Kind::Birth {
                pass_incoming: true
            }
        );
        assert_eq!((out.changed_slots, out.crossed_cuts), (1, 1));
        issued.push((Event::OpenLeft, open_left));
    }
    verify_issued(&owner, spec, &issued);
    Built {
        cuts: owner.leaf_min_suffixes(),
        owner,
        issued,
    }
}

fn verify_issued(owner: &Owner, spec: &OwnerSpec, issued: &[(Event, u128)]) {
    assert_eq!(owner.leaf_count(), 2 + spec.openings);
    let cuts = owner.leaf_min_suffixes();
    for &(event, expected) in issued {
        let idx = event.final_index(spec.openings);
        assert!(idx > 0, "true noninitial minimum");
        assert_eq!(cuts[idx], expected, "issued minimum remains minimum");
        assert_eq!(suffix_of(owner.leaf_min(idx)), expected);
        assert_eq!(owner.sorted_keys(idx)[0], full(spec.prefix, expected));
        assert!(owner.lookup(full(spec.prefix, expected)));
        assert_eq!(
            cuts.iter().filter(|&&cut| cut == expected).count(),
            1,
            "unique exact minimum"
        );
    }
}

fn partial_indices(owner: &Owner) -> Vec<usize> {
    owner
        .occupancy()
        .iter()
        .enumerate()
        .filter_map(|(idx, &count)| (usize::from(count) < B).then_some(idx))
        .collect()
}

fn carry_step(
    out: &Outcome,
    target: usize,
    dest: usize,
    tie: bool,
    displaced: Vec<u128>,
) -> CarryStep {
    assert_eq!(out.target, target);
    assert_eq!(
        out.kind,
        Kind::Carry {
            direction: Direction::Right,
            distance: D,
            dest,
            tie,
            pass_incoming: false
        }
    );
    assert_eq!(out.changed_slots, D + 1);
    assert_eq!(out.crossed_cuts, D);
    assert_eq!(out.displaced, displaced);
    CarryStep {
        target,
        dest,
        tie,
        changed_slots: out.changed_slots,
        crossed_cuts: out.crossed_cuts,
        displaced: out.displaced.clone(),
    }
}

pub(super) fn check_carries(
    owner: &Owner,
    spec: &OwnerSpec,
    issued: &[(Event, u128)],
) -> Vec<CarryStep> {
    let old_keys: BTreeSet<u128> = owner.keys().into_iter().collect();
    let mut fresh_count = 0usize;
    let mut state = owner.clone();
    let mut log = Vec::new();
    let right = CARRY_RIGHT_FRESH
        .into_iter()
        .zip([SEED1_TAIL[1], SEED1_TAIL[0]]);
    if spec.openings >= 2 {
        assert_eq!(partial_indices(&state), vec![1, 3]);
        for (fresh, displaced) in right {
            let out = state.insert(full(spec.prefix, fresh));
            log.push(carry_step(&out, 2, 3, true, vec![displaced]));
            fresh_count += 1;
        }
        assert_eq!(state.occupancy(), vec![3, 1, 3, 3]);
        assert_eq!(state.leaf_min_suffixes()[3], SEED1_TAIL[0]);
        for (fresh, displaced) in CARRY_LEFT_FRESH.into_iter().zip([SEED0[2], SEED0[1]]) {
            let out = state.insert(full(spec.prefix, fresh));
            log.push(carry_step(&out, 0, 1, false, vec![displaced]));
            fresh_count += 1;
        }
        assert_eq!(state.occupancy(), vec![3, 3, 3, 3]);
        assert_eq!(state.leaf_min_suffixes()[1], SEED0[1]);
    } else {
        assert_eq!(partial_indices(&state), vec![2]);
        for (fresh, displaced) in right {
            let out = state.insert(full(spec.prefix, fresh));
            log.push(carry_step(&out, 1, 2, false, vec![displaced]));
            fresh_count += 1;
        }
        assert_eq!(state.occupancy(), vec![3, 3, 3]);
        assert_eq!(state.leaf_min_suffixes()[2], SEED1_TAIL[0]);
    }
    for &(_, expected) in issued {
        assert!(
            state.lookup(full(spec.prefix, expected)),
            "issued minimum remains a member"
        );
    }
    let second = issued
        .iter()
        .find(|(event, _)| *event == Event::SecondLeaf)
        .expect("second leaf event")
        .1;
    assert_eq!(
        state.leaf_min_suffixes()[Event::SecondLeaf.final_index(spec.openings)],
        second,
        "target minimum remains minimum"
    );
    let carried: BTreeSet<u128> = state.keys().into_iter().collect();
    assert_eq!(carried.len(), old_keys.len() + fresh_count);
    assert!(old_keys.iter().all(|key| carried.contains(key)));
    log
}
