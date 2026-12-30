//! Actual sorted-interval leaf scope with arbitrary physical slot order.

use super::model::{Direction, Key, Kind, Occupancy, Outcome, is_partial, spacing_ok};
use std::collections::BTreeSet;

#[derive(Clone)]
struct Leaf {
    slots: Vec<Option<Key>>,
}

#[derive(Clone)]
pub struct Scope {
    b: usize,
    d: usize,
    leaves: Vec<Leaf>,
    next_id: u32,
    n: u32,
}

impl Scope {
    pub fn new(b: usize, d: usize) -> Self {
        assert!(b >= 1 && d >= 1);
        Self {
            b,
            d,
            leaves: Vec::new(),
            next_id: 0,
            n: 0,
        }
    }

    pub fn occupancy(&self) -> Occupancy {
        self.leaves
            .iter()
            .map(|leaf| leaf.slots.iter().filter(|slot| slot.is_some()).count() as u8)
            .collect()
    }

    fn count(&self, idx: usize) -> usize {
        self.leaves[idx]
            .slots
            .iter()
            .filter(|slot| slot.is_some())
            .count()
    }

    fn is_partial_leaf(&self, idx: usize) -> bool {
        is_partial(self.count(idx) as u8, self.b)
    }

    fn min_key(&self, idx: usize) -> Key {
        self.sorted_keys(idx)[0]
    }

    fn max_key(&self, idx: usize) -> Key {
        let keys = self.sorted_keys(idx);
        keys[keys.len() - 1]
    }

    pub fn sorted_keys(&self, idx: usize) -> Vec<Key> {
        let mut keys: Vec<Key> = self.leaves[idx].slots.iter().flatten().copied().collect();
        keys.sort_unstable_by_key(|key| key.order);
        assert!(!keys.is_empty(), "empty leaf");
        keys
    }

    fn min_slot(&self, idx: usize) -> (usize, Key) {
        let key = self.min_key(idx);
        let slot = self.leaves[idx]
            .slots
            .iter()
            .position(|slot| slot.is_some_and(|k| k.id == key.id))
            .expect("min slot");
        (slot, key)
    }

    fn max_slot(&self, idx: usize) -> (usize, Key) {
        let key = self.max_key(idx);
        let slot = self.leaves[idx]
            .slots
            .iter()
            .position(|slot| slot.is_some_and(|k| k.id == key.id))
            .expect("max slot");
        (slot, key)
    }

    fn first_free_slot(&self, idx: usize) -> usize {
        self.leaves[idx]
            .slots
            .iter()
            .position(|slot| slot.is_none())
            .expect("free slot")
    }

    pub fn route_gap_old(&self, rank: usize) -> usize {
        let mut target = 0;
        for (idx, leaf) in self.leaves.iter().enumerate() {
            let cut = leaf
                .slots
                .iter()
                .flatten()
                .map(|key| key.order)
                .min()
                .expect("cut");
            if (cut as usize) < rank {
                target = idx;
            } else {
                break;
            }
        }
        target
    }

    fn shift_orders(&mut self, rank: u32) {
        for leaf in &mut self.leaves {
            for key in leaf.slots.iter_mut().flatten() {
                if key.order >= rank {
                    key.order += 1;
                }
            }
        }
    }

    fn nearest_partial(&self, target: usize) -> Option<(usize, usize, bool)> {
        for distance in 1..=self.d {
            let right =
                target + distance < self.leaves.len() && self.is_partial_leaf(target + distance);
            let left = target >= distance && self.is_partial_leaf(target - distance);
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

    pub fn insert_rank(&mut self, rank: usize) -> Outcome {
        assert!(rank <= self.n as usize, "rank out of range");
        let old_occ = self.occupancy();
        let target = if self.leaves.is_empty() {
            0
        } else {
            self.route_gap_old(rank)
        };
        let old_ids: BTreeSet<u32> = self
            .leaves
            .iter()
            .flat_map(|leaf| leaf.slots.iter().flatten().map(|key| key.id))
            .collect();
        self.shift_orders(rank as u32);
        let inserted = Key {
            order: rank as u32,
            id: self.next_id,
        };
        self.next_id += 1;
        self.n += 1;
        let outcome = if self.leaves.is_empty() {
            let mut slots = vec![None; self.b];
            slots[0] = Some(inserted);
            self.leaves.push(Leaf { slots });
            Outcome {
                target: 0,
                kind: Kind::First,
                changed_slots: 1,
                crossed_cuts: 0,
                inserted,
                new_occ: vec![1],
            }
        } else if self.count(target) < self.b {
            let slot = self.first_free_slot(target);
            self.leaves[target].slots[slot] = Some(inserted);
            Outcome {
                target,
                kind: Kind::FreeRoom,
                changed_slots: 1,
                crossed_cuts: 0,
                inserted,
                new_occ: self.occupancy(),
            }
        } else if let Some((distance, dest, tie)) = self.nearest_partial(target) {
            let direction = if dest > target {
                Direction::Right
            } else {
                Direction::Left
            };
            let (changed_slots, pass_incoming) = if direction == Direction::Right {
                self.carry_right(target, dest, inserted)
            } else {
                self.carry_left(target, dest, inserted)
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
                inserted,
                new_occ: self.occupancy(),
            }
        } else {
            let (changed_slots, pass_incoming) = self.birth(target, inserted);
            Outcome {
                target,
                kind: Kind::Birth { pass_incoming },
                changed_slots,
                crossed_cuts: 1,
                inserted,
                new_occ: self.occupancy(),
            }
        };
        self.verify_after(&old_occ, &old_ids, inserted.id, &outcome);
        outcome
    }

    fn carry_right(&mut self, target: usize, dest: usize, new_key: Key) -> (usize, bool) {
        let mut changed = 0usize;
        let mut incoming = new_key;
        let mut pass_incoming = false;
        for leaf_idx in target..dest {
            let (slot, old) = self.max_slot(leaf_idx);
            if leaf_idx == target && incoming.order > old.order {
                pass_incoming = true;
                continue;
            }
            if leaf_idx == target {
                if target > 0 {
                    assert!(incoming.order > self.min_key(leaf_idx).order);
                }
            } else {
                assert!(incoming.order < self.min_key(leaf_idx).order);
            }
            assert_ne!(old.id, incoming.id);
            self.leaves[leaf_idx].slots[slot] = Some(incoming);
            incoming = old;
            changed += 1;
        }
        assert!(incoming.order < self.min_key(dest).order);
        let slot = self.first_free_slot(dest);
        self.leaves[dest].slots[slot] = Some(incoming);
        changed += 1;
        (changed, pass_incoming)
    }

    fn carry_left(&mut self, target: usize, dest: usize, new_key: Key) -> (usize, bool) {
        let mut changed = 0usize;
        let mut incoming = new_key;
        for leaf_idx in (dest + 1..=target).rev() {
            if leaf_idx == target {
                assert!(incoming.order > self.min_key(leaf_idx).order);
            } else {
                assert!(incoming.order > self.max_key(leaf_idx).order);
            }
            let (slot, old) = self.min_slot(leaf_idx);
            assert_ne!(old.id, incoming.id);
            self.leaves[leaf_idx].slots[slot] = Some(incoming);
            incoming = old;
            changed += 1;
        }
        assert!(incoming.order > self.max_key(dest).order);
        let slot = self.first_free_slot(dest);
        self.leaves[dest].slots[slot] = Some(incoming);
        changed += 1;
        (changed, false)
    }

    fn birth(&mut self, target: usize, new_key: Key) -> (usize, bool) {
        let mut changed = 0usize;
        let (slot, old) = self.max_slot(target);
        let (incoming, pass_incoming) = if new_key.order > old.order {
            (new_key, true)
        } else {
            self.leaves[target].slots[slot] = Some(new_key);
            changed += 1;
            (old, false)
        };
        let mut slots = vec![None; self.b];
        slots[0] = Some(incoming);
        changed += 1;
        self.leaves.insert(target + 1, Leaf { slots });
        (changed, pass_incoming)
    }

    fn verify_after(
        &self,
        old_occ: &Occupancy,
        old_ids: &BTreeSet<u32>,
        new_id: u32,
        outcome: &Outcome,
    ) {
        let occ = self.occupancy();
        assert_eq!(occ, outcome.new_occ, "occupancy mismatch");
        assert!(spacing_ok(&occ, self.b, self.d), "partial spacing violated");
        assert!(outcome.changed_slots <= self.d + 1, "changed slot bound");
        assert!(outcome.crossed_cuts <= self.d, "crossed cut bound");
        assert_eq!(
            old_occ.iter().copied().map(usize::from).sum::<usize>() + 1,
            occ.iter().copied().map(usize::from).sum::<usize>(),
            "insert count"
        );
        let mut ids = BTreeSet::new();
        let mut orders = BTreeSet::new();
        for leaf in &self.leaves {
            assert_eq!(leaf.slots.len(), self.b);
            for key in leaf.slots.iter().flatten() {
                assert!(ids.insert(key.id), "duplicate key id");
                assert!(orders.insert(key.order), "duplicate key order");
            }
        }
        assert_eq!(ids.len() as u32, self.n);
        assert_eq!(orders.len() as u32, self.n);
        assert_eq!(*orders.iter().next().unwrap(), 0);
        assert_eq!(*orders.iter().next_back().unwrap(), self.n - 1);
        assert!(old_ids.iter().all(|id| ids.contains(id)), "lost old key");
        assert!(ids.contains(&new_id), "lost new key");
        for pair in self.leaves.windows(2) {
            let left = pair[0].slots.iter().flatten().map(|key| key.order).max();
            let right = pair[1].slots.iter().flatten().map(|key| key.order).min();
            assert!(left < right, "leaves not globally ordered");
        }
        match &outcome.kind {
            Kind::First => assert_eq!(old_occ.len(), 0),
            Kind::FreeRoom => assert!(usize::from(old_occ[outcome.target]) < self.b),
            Kind::Carry {
                direction,
                distance,
                dest,
                tie,
                ..
            } => {
                assert_eq!(*distance, dest.abs_diff(outcome.target));
                assert!(*distance >= 1 && *distance <= self.d);
                if *tie {
                    assert_eq!(*direction, Direction::Right);
                }
                assert_eq!(*direction == Direction::Right, *dest > outcome.target);
            }
            Kind::Birth { .. } => assert!(self.leaves.len() == old_occ.len() + 1),
        }
    }

    pub fn reverse_slots(&mut self) {
        for leaf in &mut self.leaves {
            leaf.slots.reverse();
        }
    }

    pub fn unsorted_slots(&self) -> bool {
        self.leaves.iter().any(|leaf| {
            let orders: Vec<u32> = leaf.slots.iter().flatten().map(|key| key.order).collect();
            orders.windows(2).any(|pair| pair[0] > pair[1])
        })
    }

    pub fn check_state(&self) -> (u64, u64) {
        let occ = self.occupancy();
        assert!(spacing_ok(&occ, self.b, self.d));
        if occ.is_empty() {
            return (0, 1);
        }
        let mut members = 0u64;
        let mut gaps = 0u64;
        let mut cuts = Vec::with_capacity(self.leaves.len());
        for leaf_idx in 0..self.leaves.len() {
            let keys = self.sorted_keys(leaf_idx);
            cuts.push(keys[0].order as usize);
        }
        for leaf_idx in 0..self.leaves.len() {
            let keys = self.sorted_keys(leaf_idx);
            for key in &keys {
                let mut hit_leaf = 0;
                for (idx, cut) in cuts.iter().enumerate() {
                    if *cut <= key.order as usize {
                        hit_leaf = idx;
                    } else {
                        break;
                    }
                }
                assert_eq!(hit_leaf, leaf_idx, "cut route for member");
                let found = self.leaves[leaf_idx]
                    .slots
                    .iter()
                    .flatten()
                    .filter(|k| k.id == key.id)
                    .count();
                assert_eq!(found, 1, "member scan");
                assert!(
                    self.leaves
                        .iter()
                        .enumerate()
                        .all(|(idx, leaf)| idx == leaf_idx
                            || leaf.slots.iter().flatten().all(|k| k.id != key.id)),
                    "member duplicated"
                );
                members += 1;
            }
        }
        let counts: Vec<usize> = (0..self.leaves.len()).map(|i| self.count(i)).collect();
        for g in 0..=self.n as usize {
            let mut expected = 0;
            let mut prefix = 0usize;
            for (idx, &count) in counts.iter().enumerate() {
                if prefix < g {
                    expected = idx;
                    prefix += count;
                } else {
                    break;
                }
            }
            let mut routed = 0;
            for (idx, cut) in cuts.iter().enumerate() {
                if *cut < g {
                    routed = idx;
                } else {
                    break;
                }
            }
            assert_eq!(routed, expected, "gap route");
            if routed > 0 {
                assert!(cuts[routed] < g);
            }
            if routed + 1 < cuts.len() {
                assert!(cuts[routed + 1] >= g);
            }
            gaps += 1;
        }
        (members, gaps)
    }
}
