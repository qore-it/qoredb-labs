//! Independent full-ID scope for Fret: prefix-conditioned Pitch leaves.

use std::collections::BTreeSet;

pub type Full = u128;
pub const PREFIX_SHIFT: u32 = 96;
pub const SUFFIX_MAX: u128 = (1u128 << PREFIX_SHIFT) - 1;

pub fn full(prefix: u32, suffix: u128) -> Full {
    assert!(suffix <= SUFFIX_MAX);
    ((prefix as u128) << PREFIX_SHIFT) | suffix
}

pub fn prefix_of(id: Full) -> u32 {
    (id >> PREFIX_SHIFT) as u32
}

pub fn suffix_of(id: Full) -> u128 {
    id & SUFFIX_MAX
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
    pub new_occ: Vec<u8>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Leaf {
    slots: Vec<Option<Full>>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Owner {
    prefix: u32,
    b: usize,
    d: usize,
    leaves: Vec<Leaf>,
}

pub fn spacing_ok(occ: &[u8], b: usize, d: usize) -> bool {
    let mut last = None;
    for (idx, &count) in occ.iter().enumerate() {
        if count == 0 || usize::from(count) > b {
            return false;
        }
        if usize::from(count) < b {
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

    pub fn prefix(&self) -> u32 {
        self.prefix
    }

    pub fn occupancy(&self) -> Vec<u8> {
        self.leaves
            .iter()
            .map(|leaf| self.count_leaf(leaf) as u8)
            .collect()
    }

    pub fn len(&self) -> usize {
        self.leaves
            .iter()
            .map(|leaf| leaf.slots.iter().flatten().count())
            .sum()
    }

    fn count_leaf(&self, leaf: &Leaf) -> usize {
        leaf.slots.iter().filter(|slot| slot.is_some()).count()
    }

    fn count(&self, idx: usize) -> usize {
        self.count_leaf(&self.leaves[idx])
    }

    fn is_partial(&self, idx: usize) -> bool {
        let count = self.count(idx);
        count > 0 && count < self.b
    }

    fn min_slot(&self, idx: usize) -> (usize, Full) {
        self.leaves[idx]
            .slots
            .iter()
            .enumerate()
            .filter_map(|(slot, key)| key.map(|id| (slot, id)))
            .min_by_key(|(_, id)| suffix_of(*id))
            .expect("nonempty leaf")
    }

    fn max_slot(&self, idx: usize) -> (usize, Full) {
        self.leaves[idx]
            .slots
            .iter()
            .enumerate()
            .filter_map(|(slot, key)| key.map(|id| (slot, id)))
            .max_by_key(|(_, id)| suffix_of(*id))
            .expect("nonempty leaf")
    }

    fn first_free_slot(&self, idx: usize) -> usize {
        self.leaves[idx]
            .slots
            .iter()
            .position(|slot| slot.is_none())
            .expect("free slot")
    }

    fn route(&self, suffix: u128) -> usize {
        let mut target = 0;
        for (idx, leaf) in self.leaves.iter().enumerate() {
            let cut = leaf
                .slots
                .iter()
                .flatten()
                .map(|id| suffix_of(*id))
                .min()
                .expect("cut");
            if cut <= suffix {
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

    pub fn sorted_keys(&self, idx: usize) -> Vec<Full> {
        let mut keys: Vec<Full> = self.leaves[idx].slots.iter().flatten().copied().collect();
        keys.sort_unstable_by_key(|id| suffix_of(*id));
        keys
    }

    pub fn keys(&self) -> Vec<Full> {
        self.leaves
            .iter()
            .flat_map(|leaf| leaf.slots.iter().flatten().copied())
            .collect()
    }

    pub fn lookup(&self, id: Full) -> bool {
        prefix_of(id) == self.prefix
            && self
                .leaves
                .iter()
                .any(|leaf| leaf.slots.iter().flatten().any(|key| *key == id))
    }

    pub fn insert(&mut self, id: Full) -> Outcome {
        assert_eq!(prefix_of(id), self.prefix, "prefix-conditioned scope");
        let old_keys: BTreeSet<Full> = self.keys().into_iter().collect();
        assert!(!old_keys.contains(&id), "duplicate full ID");
        let suffix = suffix_of(id);
        let outcome = if self.leaves.is_empty() {
            let mut slots = vec![None; self.b];
            slots[0] = Some(id);
            self.leaves.push(Leaf { slots });
            Outcome {
                target: 0,
                kind: Kind::First,
                changed_slots: 1,
                crossed_cuts: 0,
                new_occ: vec![1],
            }
        } else {
            let target = self.route(suffix);
            if self.count(target) < self.b {
                let slot = self.first_free_slot(target);
                self.leaves[target].slots[slot] = Some(id);
                Outcome {
                    target,
                    kind: Kind::FreeRoom,
                    changed_slots: 1,
                    crossed_cuts: 0,
                    new_occ: self.occupancy(),
                }
            } else if let Some((distance, dest, tie)) = self.nearest_partial(target) {
                let direction = if dest > target {
                    Direction::Right
                } else {
                    Direction::Left
                };
                let (changed_slots, pass_incoming) = if direction == Direction::Right {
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
                    new_occ: self.occupancy(),
                }
            } else {
                let (changed_slots, pass_incoming) = self.birth(target, id);
                Outcome {
                    target,
                    kind: Kind::Birth { pass_incoming },
                    changed_slots,
                    crossed_cuts: 1,
                    new_occ: self.occupancy(),
                }
            }
        };
        self.verify_state();
        let new_keys: BTreeSet<Full> = self.keys().into_iter().collect();
        assert_eq!(new_keys.len(), old_keys.len() + 1);
        assert!(new_keys.contains(&id));
        assert!(old_keys.iter().all(|key| new_keys.contains(key)));
        assert_eq!(outcome.new_occ, self.occupancy());
        assert!(outcome.changed_slots <= self.d + 1);
        outcome
    }

    fn carry_right(&mut self, target: usize, dest: usize, id: Full) -> (usize, bool) {
        let mut incoming = id;
        let mut changed = 0;
        let mut pass_incoming = false;
        for idx in target..dest {
            let (slot, old) = self.max_slot(idx);
            if idx == target && suffix_of(incoming) > suffix_of(old) {
                pass_incoming = true;
                continue;
            }
            if idx == target {
                let min = self.min_slot(idx).1;
                assert!(suffix_of(incoming) > suffix_of(min));
            } else {
                let min = self.min_slot(idx).1;
                assert!(suffix_of(incoming) < suffix_of(min));
            }
            assert_ne!(incoming, old);
            self.leaves[idx].slots[slot] = Some(incoming);
            incoming = old;
            changed += 1;
        }
        let min_dest = self.min_slot(dest).1;
        assert!(suffix_of(incoming) < suffix_of(min_dest));
        let slot = self.first_free_slot(dest);
        self.leaves[dest].slots[slot] = Some(incoming);
        (changed + 1, pass_incoming)
    }

    fn carry_left(&mut self, target: usize, dest: usize, id: Full) -> (usize, bool) {
        let mut incoming = id;
        let mut changed = 0;
        for idx in (dest + 1..=target).rev() {
            if idx == target {
                let min = self.min_slot(idx).1;
                assert!(suffix_of(incoming) > suffix_of(min));
            } else {
                let max = self.max_slot(idx).1;
                assert!(suffix_of(incoming) > suffix_of(max));
            }
            let (slot, old) = self.min_slot(idx);
            assert_ne!(incoming, old);
            self.leaves[idx].slots[slot] = Some(incoming);
            incoming = old;
            changed += 1;
        }
        let max_dest = self.max_slot(dest).1;
        assert!(suffix_of(incoming) > suffix_of(max_dest));
        let slot = self.first_free_slot(dest);
        self.leaves[dest].slots[slot] = Some(incoming);
        (changed + 1, false)
    }

    fn birth(&mut self, target: usize, id: Full) -> (usize, bool) {
        let (slot, old) = self.max_slot(target);
        let (incoming, pass_incoming) = if suffix_of(id) > suffix_of(old) {
            (id, true)
        } else {
            self.leaves[target].slots[slot] = Some(id);
            (old, false)
        };
        let mut slots = vec![None; self.b];
        slots[0] = Some(incoming);
        self.leaves.insert(target + 1, Leaf { slots });
        let changed = if pass_incoming { 1 } else { 2 };
        (changed, pass_incoming)
    }

    pub fn map_suffixes(&mut self, f: impl Fn(u128) -> u128) {
        for leaf in &mut self.leaves {
            for slot in leaf.slots.iter_mut().flatten() {
                let suffix = f(suffix_of(*slot));
                *slot = full(self.prefix, suffix);
            }
        }
        self.verify_state();
    }

    pub fn verify_state(&self) {
        let occ = self.occupancy();
        assert!(spacing_ok(&occ, self.b, self.d), "partial spacing");
        if occ.len() >= 2 {
            assert_eq!(usize::from(occ[0]), self.b, "permanent first full leaf");
        }
        let mut seen = BTreeSet::new();
        for leaf in &self.leaves {
            assert_eq!(leaf.slots.len(), self.b);
            assert!(leaf.slots.iter().any(|slot| slot.is_some()));
            for id in leaf.slots.iter().flatten() {
                assert_eq!(prefix_of(*id), self.prefix, "prefix leakage");
                assert!(seen.insert(*id), "duplicate full ID");
            }
        }
        for pair in self.leaves.windows(2) {
            let left = pair[0]
                .slots
                .iter()
                .flatten()
                .map(|id| suffix_of(*id))
                .max()
                .expect("left max");
            let right = pair[1]
                .slots
                .iter()
                .flatten()
                .map(|id| suffix_of(*id))
                .min()
                .expect("right min");
            assert!(left < right, "leaf intervals ordered");
        }
    }
}

pub fn slot_changes(before: &Owner, after: &Owner) -> usize {
    assert_eq!(before.leaves.len(), after.leaves.len());
    before
        .leaves
        .iter()
        .zip(&after.leaves)
        .map(|(a, b)| a.slots.iter().zip(&b.slots).filter(|(x, y)| x != y).count())
        .sum()
}
