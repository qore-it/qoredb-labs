//! Tenon b=8,d=2 placement over pivot plus stable unordered residual slots.
use super::format::{
    B, D, FileKind, FilePin, Leaf, LeafPin, MAX_LEAVES, PinnedFile, Pivot, PivotFile, Prefix,
    ResidualFile, Result, Slot, Suffix, make_pin, need, route_index, validate_interval,
    validate_route,
};
use super::gate::{Gate, Meter};
use super::placement::{insert_partial, left_full, right_full};
use super::store::{Phase, Store};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct UseStats {
    pub carry_right: u64,
    pub carry_left: u64,
    pub new_leaves: u64,
    pub pass_incoming: u64,
    pub moves: u64,
    pub max_span: u8,
}

#[derive(Clone, Debug)]
pub struct NewFile {
    pub file: PinnedFile,
    pub raw: Vec<u8>,
}

pub struct Derived {
    pub new_route: Vec<LeafPin>,
    pub new_files: Vec<NewFile>,
    pub stats: UseStats,
    pub logical_pivots: u64,
    pub logical_residuals: u64,
    pub validation_members: u64,
}

struct WorkLeaf {
    id: u16,
    pivot: Pivot,
    count: u8,
    old: Option<LeafPin>,
    leaf: Option<Leaf>,
    original: Option<Leaf>,
}

impl WorkLeaf {
    fn from_pin(pin: LeafPin) -> Self {
        Self {
            id: pin.id,
            pivot: pin.pivot,
            count: pin.count(),
            old: Some(pin),
            leaf: None,
            original: None,
        }
    }
    fn born(leaf: Leaf) -> Self {
        Self {
            id: leaf.id,
            pivot: leaf.pivot,
            count: leaf.count() as u8,
            old: None,
            leaf: Some(leaf),
            original: None,
        }
    }
    fn current_pivot(&self) -> Pivot {
        self.leaf.as_ref().map_or(self.pivot, |leaf| leaf.pivot)
    }
    fn current_count(&self) -> u8 {
        self.leaf
            .as_ref()
            .map_or(self.count, |leaf| leaf.count() as u8)
    }
    fn ensure_loaded(
        &mut self,
        store: &Store,
        prefix: Prefix,
        phase: Phase,
        m: &mut Meter,
    ) -> Result<()> {
        if self.leaf.is_some() {
            return Ok(());
        }
        let old = self.old.as_ref().ok_or("new-unloaded")?;
        let pivot = store.read_pivot(&old.pivot_pin, prefix, old.id, phase, m)?;
        need(pivot.pivot == old.pivot, "old-pivot")?;
        let mut leaf = Leaf::new(old.id, old.pivot);
        if let Some(pin) = &old.residual_pin {
            let residual = store.read_residual(pin, prefix, old.id, phase, m)?;
            need(
                residual.slots.len() == usize::from(old.residual_count),
                "old-count",
            )?;
            for (i, slot) in residual.slots.iter().enumerate() {
                leaf.residuals[i] = Some(*slot);
            }
        } else {
            need(old.residual_count == 0, "old-count")?;
        }
        leaf.validate()?;
        self.original = Some(leaf.clone());
        self.leaf = Some(leaf);
        Ok(())
    }
}

struct Work {
    prefix: Prefix,
    leaves: Vec<WorkLeaf>,
    stats: UseStats,
}

impl Work {
    fn new(prefix: Prefix, route: Option<Vec<LeafPin>>) -> Self {
        Self {
            prefix,
            leaves: route
                .unwrap_or_default()
                .into_iter()
                .map(WorkLeaf::from_pin)
                .collect(),
            stats: UseStats::default(),
        }
    }
    fn cuts(&self) -> Vec<Suffix> {
        self.leaves
            .iter()
            .map(|leaf| leaf.current_pivot().suffix)
            .collect()
    }
    fn load(&mut self, idx: usize, store: &Store, phase: Phase, m: &mut Meter) -> Result<()> {
        self.leaves[idx].ensure_loaded(store, self.prefix, phase, m)
    }
    fn insert(&mut self, slot: Slot, store: &Store, phase: Phase, m: &mut Meter) -> Result<()> {
        slot.validate()?;
        if self.leaves.is_empty() {
            let leaf = Leaf::new(
                1,
                Pivot {
                    suffix: slot.suffix,
                    ordinal: slot.ordinal,
                },
            );
            leaf.validate()?;
            self.leaves.push(WorkLeaf::born(leaf));
            self.stats.new_leaves += 1;
            self.stats.moves += 1;
            return Ok(());
        }
        let cuts = self.cuts();
        let idx = route_index(&cuts, slot.suffix)?;
        self.load(idx, store, phase, m)?;
        {
            let leaf = self.leaves[idx].leaf.as_ref().ok_or("unloaded-leaf")?;
            need(leaf.pivot.suffix != slot.suffix, "duplicate-member")?;
            need(
                leaf.residuals
                    .iter()
                    .flatten()
                    .all(|residual| residual.suffix != slot.suffix),
                "duplicate-member",
            )?;
        }
        if self.leaves[idx].current_count() < B as u8 {
            let leaf = self.leaves[idx].leaf.as_mut().ok_or("unloaded-leaf")?;
            insert_partial(leaf, slot)?;
            self.stats.moves += 1;
            return Ok(());
        }
        let mut target: Option<(usize, bool, u8)> = None;
        for k in 1..=D {
            if let Some(ri) = idx.checked_add(k).filter(|&i| i < self.leaves.len())
                && self.leaves[ri].current_count() < B as u8
            {
                target = Some((ri, true, k as u8));
                break;
            }
            if let Some(li) = idx.checked_sub(k)
                && self.leaves[li].current_count() < B as u8
            {
                target = Some((li, false, k as u8));
                break;
            }
        }
        if let Some((tar, right, span)) = target {
            self.stats.max_span = self.stats.max_span.max(span);
            let mut carry = slot;
            if right {
                for j in idx..=tar {
                    self.load(j, store, phase, m)?;
                    if j == tar {
                        let leaf = self.leaves[j].leaf.as_mut().ok_or("unloaded-leaf")?;
                        insert_partial(leaf, carry)?;
                        self.stats.moves += 1;
                    } else {
                        let leaf = self.leaves[j].leaf.as_mut().ok_or("unloaded-leaf")?;
                        carry = right_full(leaf, carry, &mut self.stats)?;
                    }
                }
            } else {
                let mut j = idx;
                loop {
                    self.load(j, store, phase, m)?;
                    if j == tar {
                        let leaf = self.leaves[j].leaf.as_mut().ok_or("unloaded-leaf")?;
                        insert_partial(leaf, carry)?;
                        self.stats.moves += 1;
                        break;
                    }
                    let leaf = self.leaves[j].leaf.as_mut().ok_or("unloaded-leaf")?;
                    carry = left_full(leaf, carry, &mut self.stats)?;
                    j -= 1;
                }
            }
            return Ok(());
        }
        self.stats.max_span = self.stats.max_span.max(1);
        let leaf = self.leaves[idx].leaf.as_mut().ok_or("unloaded-leaf")?;
        let carry = right_full(leaf, slot, &mut self.stats)?;
        need(self.leaves.len() < MAX_LEAVES, "leaf cap")?;
        let max_id = self.leaves.iter().map(|leaf| leaf.id).max().unwrap_or(0);
        let id = max_id.checked_add(1).ok_or("leaf-id")?;
        need(id <= MAX_LEAVES as u16, "leaf cap")?;
        let born = Leaf::new(
            id,
            Pivot {
                suffix: carry.suffix,
                ordinal: carry.ordinal,
            },
        );
        born.validate()?;
        self.leaves.insert(idx + 1, WorkLeaf::born(born));
        self.stats.new_leaves += 1;
        self.stats.moves += 1;
        Ok(())
    }
    fn finish(&mut self, generation: u64) -> Result<(Vec<LeafPin>, Vec<NewFile>, u64, u64)> {
        let mut route = Vec::with_capacity(self.leaves.len());
        let mut files = Vec::new();
        let mut lp = 0u64;
        let mut lr = 0u64;
        for wl in &self.leaves {
            let Some(leaf) = &wl.leaf else {
                route.push(wl.old.clone().ok_or("unloaded-leaf")?);
                continue;
            };
            if let Some(old) = &wl.old {
                if Some(leaf) == wl.original.as_ref() {
                    route.push(old.clone());
                    continue;
                }
                let original = wl.original.as_ref().ok_or("missing-original")?;
                let (pivots, residuals) = Leaf::diff(Some(original), leaf);
                lp += pivots;
                lr += residuals;
                let pivot_pin = if leaf.pivot == original.pivot {
                    old.pivot_pin.clone()
                } else {
                    add_pivot(self.prefix, leaf, generation, &mut files)?
                };
                let residual_pin = if leaf.residuals == original.residuals {
                    old.residual_pin.clone()
                } else {
                    add_residual(self.prefix, leaf, generation, &mut files)?
                };
                route.push(LeafPin {
                    id: leaf.id,
                    pivot: leaf.pivot,
                    residual_count: leaf.residual_count(),
                    pivot_pin,
                    residual_pin,
                });
            } else {
                let (pivots, residuals) = Leaf::diff(None, leaf);
                lp += pivots;
                lr += residuals;
                let pivot_pin = add_pivot(self.prefix, leaf, generation, &mut files)?;
                let residual_pin = add_residual(self.prefix, leaf, generation, &mut files)?;
                route.push(LeafPin {
                    id: leaf.id,
                    pivot: leaf.pivot,
                    residual_count: leaf.residual_count(),
                    pivot_pin,
                    residual_pin,
                });
            }
        }
        validate_route(self.prefix, &route)?;
        for wl in &self.leaves {
            if let Some(leaf) = &wl.leaf {
                let at = route
                    .iter()
                    .position(|pin| pin.id == leaf.id)
                    .ok_or("leaf-missing")?;
                let next = route.get(at + 1).map(|pin| pin.pivot.suffix);
                validate_interval(leaf, next)?;
                need(
                    route[at].pivot == leaf.pivot
                        && route[at].residual_count == leaf.residual_count(),
                    "new-route",
                )?;
            }
        }
        Ok((route, files, lp, lr))
    }
}

fn add_pivot(
    prefix: Prefix,
    leaf: &Leaf,
    generation: u64,
    files: &mut Vec<NewFile>,
) -> Result<FilePin> {
    let pivot = PivotFile {
        scope: prefix.scope,
        high: prefix.high,
        id: leaf.id,
        generation,
        pivot: leaf.pivot,
    };
    let raw = pivot.encode().to_vec();
    let pin = make_pin(FileKind::Pivot, prefix, leaf.id, generation, &raw);
    files.push(NewFile {
        file: PinnedFile {
            kind: FileKind::Pivot,
            leaf: leaf.id,
            pin: pin.clone(),
        },
        raw,
    });
    Ok(pin)
}

fn add_residual(
    prefix: Prefix,
    leaf: &Leaf,
    generation: u64,
    files: &mut Vec<NewFile>,
) -> Result<Option<FilePin>> {
    if leaf.residual_count() == 0 {
        return Ok(None);
    }
    let residual = ResidualFile {
        scope: prefix.scope,
        high: prefix.high,
        id: leaf.id,
        generation,
        slots: leaf.residuals.iter().flatten().copied().collect(),
    };
    let raw = residual.encode()?;
    let pin = make_pin(FileKind::Residual, prefix, leaf.id, generation, &raw);
    files.push(NewFile {
        file: PinnedFile {
            kind: FileKind::Residual,
            leaf: leaf.id,
            pin: pin.clone(),
        },
        raw,
    });
    Ok(Some(pin))
}

pub fn derive_route(
    store: &Store,
    gate: &Gate,
    prefix: Prefix,
    inputs: &[(super::format::Answer, u64)],
    generation: u64,
    phase: Phase,
    m: &mut Meter,
) -> Result<Derived> {
    let mut work = Work::new(prefix, gate.route(prefix));
    for (answer, ordinal) in inputs {
        need(
            Prefix::of(answer.scope, &answer.name) == prefix,
            "wrong-prefix",
        )?;
        work.insert(
            Slot {
                suffix: Prefix::suffix(&answer.name),
                ordinal: *ordinal,
            },
            store,
            phase,
            m,
        )?;
    }
    let members = work
        .leaves
        .iter()
        .filter(|wl| wl.leaf.is_some())
        .map(|wl| {
            let new_count = wl.leaf.as_ref().map_or(0, |leaf| leaf.count() as u64);
            let old_count = wl.original.as_ref().map_or(0, |leaf| leaf.count() as u64);
            old_count + new_count
        })
        .sum();
    let (new_route, new_files, logical_pivots, logical_residuals) = work.finish(generation)?;
    Ok(Derived {
        new_route,
        new_files,
        stats: work.stats,
        logical_pivots,
        logical_residuals,
        validation_members: members,
    })
}
