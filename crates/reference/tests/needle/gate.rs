//! Meter, trusted selection/binding, staging, admission and retained-state accounting.
use super::format::{
    ANSWER, FilePin, High, MAX_TOTAL_PAGES, MAX_TOTAL_RULES, Result, SEAL, need, pin_bytes,
};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

macro_rules! meter_fields {
    ($($f:ident),* $(,)?) => {
        #[derive(Clone, Debug, Default, Serialize)]
        pub struct Meter { $(pub $f: u64,)* }
        impl Meter {
            pub fn merge(&mut self, other: &Meter) {
                let maxima = (self.max_edge_hops.max(other.max_edge_hops), self.max_coordinate.max(other.max_coordinate),
                    self.max_failed_coordinate.max(other.max_failed_coordinate));
                $(self.$f += other.$f;)*
                (self.max_edge_hops,self.max_coordinate,self.max_failed_coordinate)=maxima;
            }
            pub fn diff(&self, before: &Meter) -> Meter {
                Meter { $($f: self.$f - before.$f,)* }
            }
        }
    };
}

meter_fields!(
    route_reads,
    route_read_bytes,
    rule_reads,
    rule_read_bytes,
    page_reads,
    page_read_bytes,
    tape_reads,
    tape_read_bytes,
    proof_reads,
    proof_read_bytes,
    route_writes,
    route_write_bytes,
    route_readback_bytes,
    rule_writes,
    rule_write_bytes,
    rule_readback_bytes,
    page_writes,
    page_write_bytes,
    page_readback_bytes,
    tape_writes,
    tape_write_bytes,
    tape_readback_bytes,
    tape_truncated_bytes,
    retired_files,
    retired_bytes,
    abandoned_files,
    abandoned_bytes,
    recovery_read_bytes,
    recovery_rollbacks,
    recovery_validations,
    cold_refills,
    cold_refill_reads,
    cold_refill_bytes,
    derivation_reads,
    derivation_read_bytes,
    lookup_reads,
    lookup_read_bytes,
    validation_reads,
    validation_read_bytes,
    route_checks,
    route_cut_checks,
    route_cut_bytes,
    inspected_rules,
    rule_tests,
    predicate_evals,
    rule_matches,
    edge_hops,
    max_edge_hops,
    failed_coordinates,
    max_failed_coordinate,
    max_coordinate,
    logical_rules,
    logical_inputs,
    validation_sets,
    validation_pages,
    validation_members,
    validation_rules,
    replacement_overlap_bytes,
    records_submitted,
    batches_submitted,
    folds_completed,
    withheld_reads,
    admission_reserves,
    admission_releases
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Recovery {
    Clean,
    RolledBack,
    ValidatedAfter,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Staged {
    pub arena: High,
    pub footprint: (u16, u16),
    pub old_files: Vec<FilePin>,
    pub new_files: Vec<FilePin>,
    pub new_route: FilePin,
    pub tape: Vec<(u64, [u8; SEAL])>,
    pub generation: u64,
    pub committed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reader {
    pub generation: u64,
    pub policy: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Writer {
    pub generation: u64,
    pub policy: u64,
}

struct Selection {
    pin: FilePin,
    footprint: (u16, u16),
}

struct Authority {
    dir: PathBuf,
    routes: BTreeMap<High, Selection>,
    totals: (u16, u16),
    staged: Option<Staged>,
    tape_pins: BTreeMap<u64, [u8; SEAL]>,
    generation: u64,
    policy: u64,
    through: u64,
    reserved: u8,
    allowed: bool,
    dirty: bool,
}

#[derive(Clone)]
pub struct Gate(Rc<RefCell<Authority>>);

#[derive(Clone, Debug, Serialize)]
pub struct Retained {
    pub arenas: usize,
    pub route_pins: usize,
    pub route_pins_bytes: u64,
    pub arena_keys_bytes: u64,
    pub tape_pins: usize,
    pub tape_pins_bytes: u64,
    pub staged_present: bool,
    pub staged_bytes: u64,
    pub scalar_bytes: u64,
    pub rules_copied: u64,
    pub selected_pins_per_arena_max: u64,
    pub total_bytes: u64,
}

impl Gate {
    pub fn fresh(dir: &Path) -> Self {
        Self(Rc::new(RefCell::new(Authority {
            dir: dir.to_path_buf(),
            routes: BTreeMap::new(),
            totals: (0, 0),
            staged: None,
            tape_pins: BTreeMap::new(),
            generation: 0,
            policy: 0,
            through: 0,
            reserved: 0,
            allowed: true,
            dirty: false,
        })))
    }
    pub fn footprint(&self) -> (u16, u16) {
        self.0.borrow().totals
    }
    pub fn dir(&self) -> PathBuf {
        self.0.borrow().dir.clone()
    }
    pub fn same(&self, other: &Gate) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    pub fn route_pin(&self, arena: High) -> Option<FilePin> {
        self.0.borrow().routes.get(&arena).map(|v| v.pin.clone())
    }
    pub fn arenas(&self) -> Vec<High> {
        self.0.borrow().routes.keys().copied().collect()
    }
    pub fn arena_count(&self) -> usize {
        self.0.borrow().routes.len()
    }
    pub fn staged(&self) -> Option<Staged> {
        self.0.borrow().staged.clone()
    }
    pub fn generation(&self) -> u64 {
        self.0.borrow().generation
    }
    pub fn policy(&self) -> u64 {
        self.0.borrow().policy
    }
    pub fn through(&self) -> u64 {
        self.0.borrow().through
    }
    pub fn next_position(&self) -> Result<u64> {
        let next = self.through().checked_add(1).ok_or("position wrap")?;
        need(next <= u64::MAX / ANSWER as u64, "file range")?;
        Ok(next)
    }
    pub fn next_generation(&self) -> Result<u64> {
        self.generation().checked_add(1).ok_or("generation wrap")
    }
    pub fn reserved(&self) -> u8 {
        self.0.borrow().reserved
    }
    pub fn allowed(&self) -> bool {
        self.0.borrow().allowed
    }
    pub fn dirty(&self) -> bool {
        self.0.borrow().dirty
    }
    pub fn tape_pin(&self, ordinal: u64) -> Option<[u8; SEAL]> {
        self.0.borrow().tape_pins.get(&ordinal).copied()
    }
    pub fn begin_staged(&self, st: Staged) -> Result<()> {
        let mut a = self.0.borrow_mut();
        need(a.staged.is_none() && !a.dirty, "staged")?;
        let (old_pages, old_rules) = a
            .routes
            .get(&st.arena)
            .map(|s| s.footprint)
            .unwrap_or_default();
        need(
            usize::from(a.totals.0 - old_pages + st.footprint.0) <= MAX_TOTAL_PAGES,
            "global pages",
        )?;
        need(
            usize::from(a.totals.1 - old_rules + st.footprint.1) <= MAX_TOTAL_RULES,
            "global rules",
        )?;
        a.staged = Some(st);
        a.dirty = true;
        Ok(())
    }
    pub fn commit_staged(&self, arena: High, route: FilePin) -> Result<()> {
        let st = self.0.borrow().staged.clone().ok_or("staged")?;
        need(
            !st.committed && st.arena == arena && st.new_route == route,
            "staged",
        )?;
        let mut a = self.0.borrow_mut();
        let prior = a
            .routes
            .insert(
                arena,
                Selection {
                    pin: route,
                    footprint: st.footprint,
                },
            )
            .map(|s| s.footprint)
            .unwrap_or_default();
        a.totals.0 = a.totals.0 - prior.0 + st.footprint.0;
        a.totals.1 = a.totals.1 - prior.1 + st.footprint.1;
        for (ordinal, seal) in &st.tape {
            a.tape_pins.insert(*ordinal, *seal);
            a.through = *ordinal;
        }
        a.generation = st.generation;
        a.staged.as_mut().unwrap().committed = true;
        a.dirty = true;
        Ok(())
    }
    pub fn finish_clean(&self) {
        let mut a = self.0.borrow_mut();
        a.staged = None;
        a.dirty = false;
    }
    pub fn rollback_clean(&self) {
        let mut a = self.0.borrow_mut();
        a.staged = None;
        a.dirty = false;
    }
    pub fn permit(&self, allowed: bool) -> Result<()> {
        let mut a = self.0.borrow_mut();
        a.policy = a.policy.checked_add(1).ok_or("policy wrap")?;
        a.allowed = allowed;
        Ok(())
    }
    pub fn revoke(&self) -> Result<()> {
        self.permit(false)
    }
    pub fn regrant(&self) -> Result<()> {
        self.permit(true)
    }
    pub fn check_reader(&self, reader: &Reader) -> Result<()> {
        let a = self.0.borrow();
        need(reader.policy == a.policy, "old-owner")?;
        need(a.allowed, "denied")?;
        need(reader.generation == a.generation, "stale-selector")
    }
    pub fn check_writer(&self, writer: &Writer) -> Result<()> {
        let a = self.0.borrow();
        need(writer.policy == a.policy, "old-owner")?;
        need(a.allowed, "denied")?;
        need(writer.generation == a.generation, "stale-writer")
    }
    pub fn reserve(&self, count: u8) -> Result<u64> {
        let mut a = self.0.borrow_mut();
        let next = a.reserved.checked_add(count).ok_or("ninth")?;
        need(usize::from(next) <= super::format::MAX_BATCH, "ninth")?;
        a.generation = a.generation.checked_add(1).ok_or("generation wrap")?;
        a.reserved = next;
        Ok(a.generation)
    }
    pub fn release(&self, count: u8) -> Result<u64> {
        let mut a = self.0.borrow_mut();
        let next = a.reserved.checked_sub(count).ok_or("reserve underflow")?;
        a.generation = a.generation.checked_add(1).ok_or("generation wrap")?;
        a.reserved = next;
        Ok(a.generation)
    }
    pub fn retained(&self) -> Retained {
        let a = self.0.borrow();
        let route_pins = a.routes.len();
        let route_pins_bytes: u64 = a.routes.values().map(|s| pin_bytes(&s.pin) + 4).sum();
        let tape_pins = a.tape_pins.len();
        let tape_pins_bytes = tape_pins as u64 * (8 + SEAL as u64);
        let staged_bytes = a.staged.as_ref().map_or(0, |st| {
            let old: u64 = st.old_files.iter().map(pin_bytes).sum();
            let new: u64 = st.new_files.iter().map(pin_bytes).sum();
            4 + 4 + 8 + 1 + old + new + pin_bytes(&st.new_route) + st.tape.len() as u64 * 40
        });
        let scalar_bytes = 3 * 8 + 3 + 4;
        Retained {
            arenas: route_pins,
            route_pins,
            route_pins_bytes,
            arena_keys_bytes: route_pins as u64 * 4,
            tape_pins,
            tape_pins_bytes,
            staged_present: a.staged.is_some(),
            staged_bytes,
            scalar_bytes,
            rules_copied: 0,
            selected_pins_per_arena_max: u64::from(route_pins > 0),
            total_bytes: route_pins_bytes
                + route_pins as u64 * 4
                + tape_pins_bytes
                + staged_bytes
                + scalar_bytes,
        }
    }
}
