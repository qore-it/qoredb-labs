//! Meter, trusted in-process gate, pins, admission and retained-state accounting.
use super::format::{ANSWER, FRONT, FilePin, LeafPin, PinnedFile, Prefix, Result, need, pin_bytes};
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
            pub fn merge(&mut self, other: &Meter) { $(self.$f += other.$f;)* }
            pub fn diff(&self, before: &Meter) -> Meter {
                Meter { $($f: self.$f - before.$f,)* }
            }
        }
    };
}

meter_fields!(
    lookup_pivot_reads,
    lookup_pivot_bytes,
    lookup_residual_reads,
    lookup_residual_bytes,
    deriv_pivot_reads,
    deriv_pivot_bytes,
    deriv_residual_reads,
    deriv_residual_bytes,
    validation_pivot_reads,
    validation_residual_reads,
    validation_read_bytes,
    validation_sets,
    validation_members,
    pivot_writes,
    pivot_write_bytes,
    pivot_readback_bytes,
    residual_writes,
    residual_write_bytes,
    residual_readback_bytes,
    tape_reads,
    tape_read_bytes,
    tape_writes,
    tape_write_bytes,
    tape_readback_bytes,
    tape_truncated_bytes,
    proof_reads,
    proof_read_bytes,
    retired_files,
    retired_bytes,
    abandoned_files,
    abandoned_bytes,
    recovery_read_bytes,
    recovery_rollbacks,
    recovery_validations,
    logical_pivots,
    logical_residuals,
    carry_right,
    carry_left,
    new_leaves,
    pass_incoming,
    moves,
    route_checks,
    route_minima_bytes,
    admission_reserves,
    admission_releases,
    replacement_overlap_bytes,
    records_submitted,
    groups_submitted
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Recovery {
    Clean,
    RolledBack,
    ValidatedAfter,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Staged {
    pub prefix: Prefix,
    pub old_files: Vec<FilePin>,
    pub new_files: Vec<PinnedFile>,
    pub tape: Vec<(u64, [u8; 32])>,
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

struct Authority {
    dir: PathBuf,
    routes: BTreeMap<Prefix, Vec<LeafPin>>,
    staged: Option<Staged>,
    tape_pins: BTreeMap<u64, [u8; 32]>,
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
    pub routes: usize,
    pub leaves: usize,
    pub pivot_pins: usize,
    pub residual_pins: usize,
    pub pivot_pins_bytes: u64,
    pub residual_pins_bytes: u64,
    pub resident_minima_bytes: u64,
    pub route_keys_bytes: u64,
    pub staged_present: bool,
    pub staged_bytes: u64,
    pub tape_pins: usize,
    pub tape_pins_bytes: u64,
    pub scalar_bytes: u64,
    pub total_bytes: u64,
}

fn staged_file_bytes(file: &PinnedFile) -> u64 {
    1 + 2 + pin_bytes(&file.pin)
}

impl Gate {
    pub fn fresh(dir: &Path) -> Self {
        Self(Rc::new(RefCell::new(Authority {
            dir: dir.to_path_buf(),
            routes: BTreeMap::new(),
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
    pub fn dir(&self) -> PathBuf {
        self.0.borrow().dir.clone()
    }
    pub fn same(&self, other: &Gate) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    pub fn route(&self, prefix: Prefix) -> Option<Vec<LeafPin>> {
        self.0.borrow().routes.get(&prefix).cloned()
    }
    pub fn routes(&self) -> BTreeMap<Prefix, Vec<LeafPin>> {
        self.0.borrow().routes.clone()
    }
    pub fn route_count(&self) -> usize {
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
    pub fn tape_pin(&self, ordinal: u64) -> Option<[u8; 32]> {
        self.0.borrow().tape_pins.get(&ordinal).copied()
    }
    pub fn begin_staged(&self, st: Staged) -> Result<()> {
        let mut a = self.0.borrow_mut();
        need(a.staged.is_none() && !a.dirty, "staged")?;
        a.staged = Some(st);
        a.dirty = true;
        Ok(())
    }
    pub fn commit_staged(&self, route: Vec<LeafPin>) -> Result<()> {
        let st = self.0.borrow().staged.clone().ok_or("staged")?;
        need(!st.committed, "staged")?;
        let mut a = self.0.borrow_mut();
        a.routes.insert(st.prefix, route);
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
        need(next <= FRONT as u8, "ninth")?;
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
        let mut pivot_pins = 0usize;
        let mut residual_pins = 0usize;
        let mut pivot_pins_bytes = 0u64;
        let mut residual_pins_bytes = 0u64;
        let mut leaves = 0usize;
        for route in a.routes.values() {
            leaves += route.len();
            for leaf in route {
                pivot_pins += 1;
                pivot_pins_bytes += pin_bytes(&leaf.pivot_pin);
                if let Some(pin) = &leaf.residual_pin {
                    residual_pins += 1;
                    residual_pins_bytes += pin_bytes(pin);
                }
            }
        }
        // Leaf id, pivot suffix and position, and residual count.
        let resident_minima_bytes = leaves as u64 * 23;
        let route_keys_bytes = a.routes.len() as u64 * 5;
        let staged_bytes = a.staged.as_ref().map_or(0, |st| {
            let old: u64 = st.old_files.iter().map(pin_bytes).sum();
            let new: u64 = st.new_files.iter().map(staged_file_bytes).sum();
            5 + 8 + 1 + 3 + old + new + st.tape.len() as u64 * 40
        });
        let tape_pins = a.tape_pins.len();
        let tape_pins_bytes = tape_pins as u64 * 40;
        let scalar_bytes = 27;
        Retained {
            routes: a.routes.len(),
            leaves,
            pivot_pins,
            residual_pins,
            pivot_pins_bytes,
            residual_pins_bytes,
            resident_minima_bytes,
            route_keys_bytes,
            staged_present: a.staged.is_some(),
            staged_bytes,
            tape_pins,
            tape_pins_bytes,
            scalar_bytes,
            total_bytes: pivot_pins_bytes
                + residual_pins_bytes
                + resident_minima_bytes
                + route_keys_bytes
                + staged_bytes
                + tape_pins_bytes
                + scalar_bytes,
        }
    }
}
