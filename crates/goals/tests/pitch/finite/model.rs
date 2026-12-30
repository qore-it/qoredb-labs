//! Shared leaf/occupancy types and the independent occupancy-vector rule.

pub type Occupancy = Vec<u8>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    pub order: u32,
    pub id: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    Left,
    Right,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Kind {
    First,
    FreeRoom,
    Carry {
        direction: Direction,
        distance: usize,
        dest: usize,
        tie: bool,
        pass_incoming: bool,
    },
    Birth {
        pass_incoming: bool,
    },
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Outcome {
    pub target: usize,
    pub kind: Kind,
    pub changed_slots: usize,
    pub crossed_cuts: usize,
    pub inserted: Key,
    pub new_occ: Occupancy,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum OccKind {
    First,
    FreeRoom,
    Carry {
        direction: Direction,
        distance: usize,
        dest: usize,
        tie: bool,
    },
    Birth,
}

pub fn is_partial(count: u8, b: usize) -> bool {
    count > 0 && usize::from(count) < b
}

pub fn spacing_ok(occ: &Occupancy, b: usize, d: usize) -> bool {
    let mut last = None;
    for (idx, &count) in occ.iter().enumerate() {
        if count == 0 || usize::from(count) > b {
            return false;
        }
        if is_partial(count, b) {
            if let Some(prev) = last
                && idx - prev - 1 < d
            {
                return false;
            }
            last = Some(idx);
        }
    }
    true
}

pub fn occ_step(occ: &Occupancy, target: usize, b: usize, d: usize) -> (Occupancy, OccKind) {
    if occ.is_empty() {
        return (vec![1], OccKind::First);
    }
    assert!(spacing_ok(occ, b, d), "independent input violates spacing");
    assert!(target < occ.len(), "target out of range");
    let mut next = occ.clone();
    if usize::from(next[target]) < b {
        next[target] += 1;
        return (next, OccKind::FreeRoom);
    }
    let mut found = None;
    for distance in 1..=d {
        let right = target + distance < next.len() && is_partial(next[target + distance], b);
        let left = target >= distance && is_partial(next[target - distance], b);
        if right && left {
            found = Some((distance, target + distance, true));
            break;
        }
        if right {
            found = Some((distance, target + distance, false));
            break;
        }
        if left {
            found = Some((distance, target - distance, false));
            break;
        }
    }
    if let Some((distance, dest, tie)) = found {
        next[dest] += 1;
        let direction = if dest > target {
            Direction::Right
        } else {
            Direction::Left
        };
        (
            next,
            OccKind::Carry {
                direction,
                distance,
                dest,
                tie,
            },
        )
    } else {
        next.insert(target + 1, 1);
        (next, OccKind::Birth)
    }
}

impl Kind {
    pub fn matches(&self, expected: &OccKind) -> bool {
        match (self, expected) {
            (Kind::First, OccKind::First)
            | (Kind::FreeRoom, OccKind::FreeRoom)
            | (Kind::Birth { .. }, OccKind::Birth) => true,
            (
                Kind::Carry {
                    direction,
                    distance,
                    dest,
                    tie,
                    ..
                },
                OccKind::Carry {
                    direction: ed,
                    distance: edist,
                    dest: edest,
                    tie: etie,
                },
            ) => direction == ed && distance == edist && dest == edest && tie == etie,
            _ => false,
        }
    }
}
