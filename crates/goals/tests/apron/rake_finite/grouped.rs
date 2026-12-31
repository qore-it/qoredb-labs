use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Clone)]
struct Leaf {
    slots: Vec<Option<u32>>,
}

impl Leaf {
    fn members(&self) -> BTreeSet<u32> {
        self.slots.iter().flatten().copied().collect()
    }

    fn count(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    fn min_ord(&self) -> (u32, usize) {
        let mut best = (u32::MAX, 0);
        for (i, s) in self.slots.iter().enumerate() {
            if let Some(v) = *s
                && v < best.0
            {
                best = (v, i);
            }
        }
        best
    }

    fn min_slot(&self) -> (usize, u32) {
        let (v, i) = self.min_ord();
        (i, v)
    }

    fn max_slot(&self) -> (usize, u32) {
        let mut best = (0usize, 0u32);
        let mut seen = false;
        for (i, s) in self.slots.iter().enumerate() {
            if let Some(v) = *s
                && (!seen || v > best.1)
            {
                best = (i, v);
                seen = true;
            }
        }
        best
    }

    fn first_free(&self) -> usize {
        self.slots.iter().position(|s| s.is_none()).unwrap()
    }

    fn is_partial(&self, b: usize) -> bool {
        let c = self.count();
        c > 0 && c < b
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Right { target: usize, dest: usize },
    Left { target: usize, dest: usize },
    Birth { target: usize, pass: bool },
    Other,
}

#[derive(Clone)]
struct Scope {
    b: usize,
    d: usize,
    leaves: Vec<Leaf>,
}

impl Scope {
    fn route(&self, value: u32) -> usize {
        let mut target = 0;
        for (i, leaf) in self.leaves.iter().enumerate() {
            if leaf.min_ord().0 < value {
                target = i;
            } else {
                break;
            }
        }
        target
    }

    fn nearest_partial(&self, target: usize) -> Option<usize> {
        for dist in 1..=self.d {
            if target + dist < self.leaves.len() && self.leaves[target + dist].is_partial(self.b) {
                return Some(target + dist);
            }
            if target >= dist && self.leaves[target - dist].is_partial(self.b) {
                return Some(target - dist);
            }
        }
        None
    }

    fn carry_right(&mut self, target: usize, dest: usize, incoming: u32) -> Move {
        let mut cur = incoming;
        for (idx, leaf) in self.leaves.iter_mut().enumerate().take(dest).skip(target) {
            let (slot, old) = leaf.max_slot();
            if idx == target && cur > old {
                continue;
            }
            if idx == target {
                assert!(cur > leaf.min_ord().0);
            } else {
                assert!(cur < leaf.min_ord().0);
            }
            assert_ne!(old, cur);
            leaf.slots[slot] = Some(cur);
            cur = old;
        }
        assert!(cur < self.leaves[dest].min_ord().0);
        let slot = self.leaves[dest].first_free();
        self.leaves[dest].slots[slot] = Some(cur);
        Move::Right { target, dest }
    }

    fn carry_left(&mut self, target: usize, dest: usize, incoming: u32) -> Move {
        let mut cur = incoming;
        for idx in (dest + 1..=target).rev() {
            if idx == target {
                assert!(cur > self.leaves[idx].min_ord().0);
            } else {
                assert!(cur > self.leaves[idx].max_slot().1);
            }
            let (slot, old) = self.leaves[idx].min_slot();
            assert_ne!(old, cur);
            self.leaves[idx].slots[slot] = Some(cur);
            cur = old;
        }
        assert!(cur > self.leaves[dest].max_slot().1);
        let slot = self.leaves[dest].first_free();
        self.leaves[dest].slots[slot] = Some(cur);
        Move::Left { target, dest }
    }

    fn birth(&mut self, target: usize, new_value: u32) -> Move {
        let (slot, old) = self.leaves[target].max_slot();
        let (incoming, pass) = if new_value > old {
            (new_value, true)
        } else {
            self.leaves[target].slots[slot] = Some(new_value);
            (old, false)
        };
        let mut slots = vec![None; self.b];
        slots[0] = Some(incoming);
        self.leaves.insert(target + 1, Leaf { slots });
        Move::Birth { target, pass }
    }

    fn insert_value(&mut self, value: u32) -> Move {
        let target = self.route(value);
        if self.leaves[target].count() < self.b {
            let slot = self.leaves[target].first_free();
            self.leaves[target].slots[slot] = Some(value);
            return Move::Other;
        }
        match self.nearest_partial(target) {
            Some(dest) if dest > target => self.carry_right(target, dest, value),
            Some(dest) => self.carry_left(target, dest, value),
            None => self.birth(target, value),
        }
    }
}

fn full_leaf(idx: usize, b: usize) -> Leaf {
    let mut slots = vec![None; b];
    let vals: Vec<u32> = (0..b).map(|i| idx as u32 * 1000 + 20 * i as u32).collect();
    for (slot, v) in vals.into_iter().rev().enumerate() {
        slots[slot] = Some(v);
    }
    Leaf { slots }
}

fn singleton_leaf(idx: usize, b: usize) -> Leaf {
    let mut slots = vec![None; b];
    slots[b - 1] = Some(idx as u32 * 1000 + 5);
    Leaf { slots }
}

fn right_layout(b: usize, d: usize) -> (Scope, usize, usize) {
    let target = 1;
    let dest = target + d;
    let mut leaves: Vec<Leaf> = (0..dest).map(|i| full_leaf(i, b)).collect();
    leaves.push(singleton_leaf(dest, b));
    (Scope { b, d, leaves }, target, dest)
}

fn left_layout(b: usize, d: usize) -> (Scope, usize) {
    let target = d;
    let mut leaves: Vec<Leaf> = (0..=target).map(|i| full_leaf(i, b)).collect();
    leaves[0] = singleton_leaf(0, b);
    (Scope { b, d, leaves }, target)
}

fn free_slots(leaves: &[Leaf]) -> usize {
    leaves
        .iter()
        .map(|l| l.slots.iter().filter(|s| s.is_none()).count())
        .sum()
}

struct Diff {
    total: usize,
    promoted: usize,
    residual: usize,
    cleanup: usize,
    promoted_ids: Vec<Value>,
    cleanup_ids: Vec<Value>,
}

fn diff(old: &[Leaf], new: &[Leaf]) -> Diff {
    assert_eq!(old.len(), new.len());
    let mut out = Diff {
        total: 0,
        promoted: 0,
        residual: 0,
        cleanup: 0,
        promoted_ids: Vec::new(),
        cleanup_ids: Vec::new(),
    };
    for (idx, (a, b)) in old.iter().zip(new).enumerate() {
        let am = a.members();
        let bm = b.members();
        let (amin, _) = a.min_ord();
        let (bmin, _) = b.min_ord();
        // Each synthetic identity has a unique, immutable decision.
        let pc = amin != bmin;
        let mut ar = am.clone();
        ar.remove(&amin);
        let mut br = bm.clone();
        br.remove(&bmin);
        let common = ar.intersection(&br).count();
        let rc = ar.len().max(br.len()) - common;
        let cleaned: Vec<u32> = ar.difference(&br).copied().collect();
        out.total += usize::from(pc) + rc;
        out.promoted += usize::from(pc);
        out.residual += rc;
        out.cleanup += cleaned.len();
        if pc {
            out.promoted_ids.push(json!([idx, amin, bmin]));
        }
        if !cleaned.is_empty() {
            out.cleanup_ids.push(json!([idx, cleaned]));
        }
    }
    out
}

fn compositions(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    let mut out = Vec::new();
    for first in 1..=n {
        for mut tail in compositions(n - first) {
            let mut v = vec![first];
            v.append(&mut tail);
            out.push(v);
        }
    }
    out
}

pub fn verify() -> Value {
    let mut rows = Vec::new();
    let mut rows_checks = 0u64;
    let mut batch_checks = 0u64;
    let mut birth_checks = 0u64;
    let mut left_checks = 0u64;
    let mut left_example = None;

    for b in 2..=6 {
        for d in 1..=3 {
            for k in 1..=b - 1 {
                let (mut scope, target, dest) = right_layout(b, d);
                let before = scope.leaves.clone();
                let free_before = free_slots(&scope.leaves);
                let names: Vec<u32> = (1..=k)
                    .map(|r| target as u32 * 1000 + 2 * r as u32)
                    .collect();
                let initial_second = target as u32 * 1000 + 20;
                assert!(
                    names
                        .iter()
                        .all(|&x| x > target as u32 * 1000 && x < initial_second)
                );
                for &x in &names {
                    assert_eq!(scope.insert_value(x), Move::Right { target, dest });
                }
                let dg = diff(&before, &scope.leaves);
                let expected = (d + 1) * k + d;
                assert_eq!(dg.total, expected);
                assert_eq!(dg.promoted, d);
                assert_eq!(dg.residual, (d + 1) * k);
                assert_eq!(dg.cleanup, d * k);
                assert_eq!(dg.promoted_ids.len(), d);
                let free_after = free_slots(&scope.leaves);
                assert_eq!(free_before, b - 1);
                assert_eq!(free_after, b - 1 - k);
                let row = rows.len() + 1;
                rows.push(json!({
                    "row": row,
                    "id": format!("b{b}d{d}k{k}"),
                    "b": b, "d": d, "k": k,
                    "expected": expected,
                    "changed": dg.total,
                    "promoted": dg.promoted,
                    "residual": dg.residual,
                    "cleanup": dg.cleanup,
                    "free_before": free_before,
                    "free_after": free_after,
                    "promoted_ids": dg.promoted_ids,
                    "cleanup_ids": dg.cleanup_ids,
                }));
                rows_checks += 1;

                for comp in compositions(k) {
                    let (mut s2, t2, dst2) = right_layout(b, d);
                    let mut off = 0usize;
                    let mut total = 0usize;
                    let mut promoted = 0usize;
                    let mut residual = 0usize;
                    let mut cleanup = 0usize;
                    for c in &comp {
                        let pre = s2.leaves.clone();
                        for r in off + 1..=off + c {
                            assert_eq!(
                                s2.insert_value(t2 as u32 * 1000 + 2 * r as u32),
                                Move::Right {
                                    target: t2,
                                    dest: dst2
                                }
                            );
                        }
                        off += c;
                        let dd = diff(&pre, &s2.leaves);
                        assert_eq!(dd.total, (d + 1) * c + d);
                        assert_eq!(dd.promoted, d);
                        assert_eq!(dd.residual, (d + 1) * c);
                        assert_eq!(dd.cleanup, d * c);
                        total += dd.total;
                        promoted += dd.promoted;
                        residual += dd.residual;
                        cleanup += dd.cleanup;
                    }
                    let p = comp.len();
                    assert_eq!(off, k);
                    assert_eq!(total, (d + 1) * k + d * p);
                    assert_eq!(promoted, d * p);
                    assert_eq!(residual, (d + 1) * k);
                    assert_eq!(cleanup, d * k);
                    assert!(total >= expected);
                    batch_checks += 1;
                }

                let birth_idx = target + d - 1;
                let leaves: Vec<Leaf> = (0..=birth_idx).map(|i| full_leaf(i, b)).collect();
                let mut sb = Scope { b, d, leaves };
                let pre_birth = sb.leaves.clone();
                let birth_value = (birth_idx + 1) as u32 * 1000 + 5;
                assert_eq!(
                    sb.insert_value(birth_value),
                    Move::Birth {
                        target: birth_idx,
                        pass: true
                    }
                );
                assert_eq!(sb.leaves.len(), pre_birth.len() + 1);
                for (i, l) in pre_birth.iter().enumerate() {
                    assert_eq!(l.slots, sb.leaves[i].slots);
                }
                assert_eq!(sb.leaves[birth_idx + 1].count(), 1);
                assert_eq!(sb.leaves[birth_idx + 1].min_ord().0, birth_value);
                let after_birth = sb.leaves.clone();
                for r in 1..=k {
                    assert_eq!(
                        sb.insert_value(target as u32 * 1000 + 2 * r as u32),
                        Move::Right {
                            target,
                            dest: birth_idx + 1
                        }
                    );
                }
                let db = diff(&after_birth, &sb.leaves);
                assert_eq!(db.total, (d + 1) * k + d);
                assert_eq!(db.promoted, d);
                assert_eq!(db.cleanup, d * k);
                assert_eq!(free_slots(&after_birth), b - 1);
                assert_eq!(free_slots(&sb.leaves), b - 1 - k);
                birth_checks += 1;
            }
        }
    }

    for b in 2..=6 {
        for d in 1..=3 {
            let (mut scope, target) = left_layout(b, d);
            let before = scope.leaves.clone();
            let new_value = target as u32 * 1000 + 2;
            assert_eq!(
                scope.insert_value(new_value),
                Move::Left { target, dest: 0 }
            );
            let dl = diff(&before, &scope.leaves);
            assert_eq!(dl.total, 2 * d);
            assert_eq!(dl.promoted, d);
            assert_eq!(dl.residual, d);
            assert_ne!(dl.total, 2 * d + 1);
            if b == 4 && d == 2 {
                left_example = Some(json!({
                    "b": b, "d": d, "k": 1,
                    "changed": dl.total, "promoted": dl.promoted,
                    "residual": dl.residual, "cleanup": dl.cleanup,
                    "right_formula_would_be": 2 * d + 1,
                    "promoted_ids": dl.promoted_ids,
                }));
            }
            left_checks += 1;
        }
    }

    let mut excluded = Vec::new();
    for b in 2..=6 {
        let (mut scope, target, dest) = right_layout(b, 1);
        let before = scope.leaves.clone();
        let x = 1500u32;
        assert_eq!(scope.insert_value(x), Move::Right { target, dest });
        let de = diff(&before, &scope.leaves);
        assert_eq!(de.total, 2);
        excluded.push(json!({
            "b": b, "d": 1, "k": 1, "new_value": x,
            "changed": de.total, "expected_if_between_two_smallest": 3,
        }));
    }

    json!({
        "formula": "(d+1)*k+d",
        "batch_formula": "(d+1)*k+d*p",
        "rows_count": rows.len(),
        "rows_checks": rows_checks,
        "batch_partition_checks": batch_checks,
        "birth_checks": birth_checks,
        "left_checks": left_checks,
        "rows": rows,
        "left_example": left_example,
        "excluded": {
            "above_target_max_below_next_cut": excluded,
            "k_zero_is_noop": true,
            "k_at_least_b_exceeds_singleton_capacity": true,
        },
    })
}
