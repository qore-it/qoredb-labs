//! Small independent ordered-leaf owner used by finite Lintel histories.

use std::collections::BTreeSet;

pub const PREFIX_SHIFT: u32 = 96;
pub const SUFFIX_MAX: u128 = (1u128 << PREFIX_SHIFT) - 1;

pub fn full(prefix: u32, suffix: u128) -> u128 {
    assert!(suffix <= SUFFIX_MAX);
    ((prefix as u128) << PREFIX_SHIFT) | suffix
}

pub fn suffix_of(id: u128) -> u128 {
    id & SUFFIX_MAX
}

pub fn prefix_of(id: u128) -> u32 {
    (id >> PREFIX_SHIFT) as u32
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
    pub displaced: Vec<u128>,
    pub new_occ: Vec<u8>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Owner {
    prefix: u32,
    b: usize,
    d: usize,
    // Slots are kept sorted; physical slot order is irrelevant to Pitch.
    leaves: Vec<Vec<u128>>,
}

fn insert_sorted(leaf: &mut Vec<u128>, key: u128) {
    let at = leaf.partition_point(|&old| old < key);
    assert!(at == leaf.len() || leaf[at] != key, "duplicate key");
    leaf.insert(at, key);
}

impl Owner {
    pub fn new(prefix: u32, b: usize, d: usize) -> Self {
        assert!(b >= 2 && d >= 1);
        Self {
            prefix,
            b,
            d,
            leaves: Vec::new(),
        }
    }

    pub fn occupancy(&self) -> Vec<u8> {
        self.leaves.iter().map(|leaf| leaf.len() as u8).collect()
    }

    pub fn len(&self) -> usize {
        self.leaves.iter().map(Vec::len).sum()
    }

    pub fn leaf_count(&self) -> usize {
        self.leaves.len()
    }

    pub fn leaf_min(&self, idx: usize) -> u128 {
        *self.leaves[idx].first().expect("nonempty leaf")
    }

    pub fn leaf_min_suffixes(&self) -> Vec<u128> {
        self.leaves
            .iter()
            .map(|leaf| suffix_of(*leaf.first().expect("nonempty leaf")))
            .collect()
    }

    pub fn sorted_keys(&self, idx: usize) -> &[u128] {
        &self.leaves[idx]
    }

    pub fn keys(&self) -> Vec<u128> {
        self.leaves.iter().flatten().copied().collect()
    }

    pub fn lookup(&self, id: u128) -> bool {
        prefix_of(id) == self.prefix
            && self
                .leaves
                .iter()
                .any(|leaf| leaf.binary_search(&id).is_ok())
    }

    fn is_partial(&self, idx: usize) -> bool {
        let count = self.leaves[idx].len();
        count > 0 && count < self.b
    }

    fn route(&self, id: u128) -> usize {
        let mut target = 0;
        for (idx, leaf) in self.leaves.iter().enumerate() {
            if *leaf.first().expect("nonempty leaf") <= id {
                target = idx;
            } else {
                break;
            }
        }
        target
    }

    fn nearest_partial(&self, target: usize) -> Option<(usize, usize, bool)> {
        for distance in 1..=self.d {
            let right = target + distance < self.leaves.len() && self.is_partial(target + distance);
            let left = target >= distance && self.is_partial(target - distance);
            if right && left {
                return Some((distance, target + distance, true));
            }
            if right {
                return Some((distance, target + distance, false));
            }
            if left {
                return Some((distance, target - distance, false));
            }
        }
        None
    }

    pub fn insert(&mut self, id: u128) -> Outcome {
        assert_eq!(prefix_of(id), self.prefix, "prefix-conditioned owner");
        assert!(!self.lookup(id), "duplicate full ID");
        let before = self.len();
        let outcome = if self.leaves.is_empty() {
            self.leaves.push(vec![id]);
            Outcome {
                target: 0,
                kind: Kind::First,
                changed_slots: 1,
                crossed_cuts: 0,
                displaced: Vec::new(),
                new_occ: self.occupancy(),
            }
        } else {
            let target = self.route(id);
            if self.leaves[target].len() < self.b {
                insert_sorted(&mut self.leaves[target], id);
                Outcome {
                    target,
                    kind: Kind::FreeRoom,
                    changed_slots: 1,
                    crossed_cuts: 0,
                    displaced: Vec::new(),
                    new_occ: self.occupancy(),
                }
            } else if let Some((distance, dest, tie)) = self.nearest_partial(target) {
                let direction = if dest > target {
                    Direction::Right
                } else {
                    Direction::Left
                };
                let (changed_slots, pass_incoming, displaced) = if direction == Direction::Right {
                    self.carry_right(target, dest, id)
                } else {
                    self.carry_left(target, dest, id)
                };
                Outcome {
                    target,
                    kind: Kind::Carry {
                        direction,
                        distance,
                        dest,
                        tie,
                        pass_incoming,
                    },
                    changed_slots,
                    crossed_cuts: distance,
                    displaced,
                    new_occ: self.occupancy(),
                }
            } else {
                let (changed_slots, pass_incoming, displaced) = self.birth(target, id);
                Outcome {
                    target,
                    kind: Kind::Birth { pass_incoming },
                    changed_slots,
                    crossed_cuts: 1,
                    displaced,
                    new_occ: self.occupancy(),
                }
            }
        };
        self.verify_state();
        assert_eq!(self.len(), before + 1);
        outcome
    }

    fn carry_right(&mut self, target: usize, dest: usize, id: u128) -> (usize, bool, Vec<u128>) {
        let mut incoming = id;
        let mut changed = 0;
        let mut pass_incoming = false;
        let mut displaced = Vec::new();
        for (idx, leaf) in self.leaves.iter_mut().enumerate().take(dest).skip(target) {
            let old_max = *leaf.last().expect("full leaf");
            if idx == target && incoming > old_max {
                pass_incoming = true;
                continue;
            }
            if idx == target {
                assert!(incoming > leaf[0]);
            } else {
                assert!(incoming < leaf[0]);
            }
            leaf.pop();
            insert_sorted(leaf, incoming);
            displaced.push(suffix_of(old_max));
            incoming = old_max;
            changed += 1;
        }
        let min_dest = self.leaves[dest][0];
        assert!(incoming < min_dest);
        insert_sorted(&mut self.leaves[dest], incoming);
        (changed + 1, pass_incoming, displaced)
    }

    fn carry_left(&mut self, target: usize, dest: usize, id: u128) -> (usize, bool, Vec<u128>) {
        let mut incoming = id;
        let mut changed = 0;
        let mut displaced = Vec::new();
        for idx in (dest + 1..=target).rev() {
            if idx == target {
                assert!(incoming > self.leaves[idx][0]);
            } else {
                assert!(incoming > *self.leaves[idx].last().expect("full leaf"));
            }
            let old_min = self.leaves[idx][0];
            self.leaves[idx].remove(0);
            insert_sorted(&mut self.leaves[idx], incoming);
            displaced.push(suffix_of(old_min));
            incoming = old_min;
            changed += 1;
        }
        let max_dest = *self.leaves[dest].last().expect("partial leaf");
        assert!(incoming > max_dest);
        insert_sorted(&mut self.leaves[dest], incoming);
        (changed + 1, false, displaced)
    }

    fn birth(&mut self, target: usize, id: u128) -> (usize, bool, Vec<u128>) {
        let old_max = *self.leaves[target].last().expect("full leaf");
        if id > old_max {
            self.leaves.insert(target + 1, vec![id]);
            (1, true, Vec::new())
        } else {
            assert!(id > self.leaves[target][0]);
            self.leaves[target].pop();
            insert_sorted(&mut self.leaves[target], id);
            self.leaves.insert(target + 1, vec![old_max]);
            (2, false, vec![suffix_of(old_max)])
        }
    }

    pub fn verify_state(&self) {
        let mut seen = BTreeSet::new();
        let mut last_partial: Option<usize> = None;
        for (idx, leaf) in self.leaves.iter().enumerate() {
            assert!(!leaf.is_empty() && leaf.len() <= self.b, "leaf load");
            assert!(leaf.windows(2).all(|pair| pair[0] < pair[1]), "sorted");
            for &id in leaf {
                assert_eq!(prefix_of(id), self.prefix, "prefix leakage");
                assert!(seen.insert(id), "duplicate full ID");
            }
            if leaf.len() < self.b {
                if let Some(previous) = last_partial {
                    assert!(idx - previous > self.d, "partial spacing");
                }
                last_partial = Some(idx);
            }
        }
        if self.leaves.len() >= 2 {
            assert_eq!(self.leaves[0].len(), self.b, "permanent first full leaf");
        }
        for pair in self.leaves.windows(2) {
            assert!(pair[0].last() < pair[1].first(), "ordered leaf intervals");
        }
    }
}
