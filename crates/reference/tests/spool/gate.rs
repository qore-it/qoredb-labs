//! Meter, trusted sparse gate, pins and retained-state accounting.
use super::format::{FRONT, Prefix, Result, need};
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
    owner_reads,
    owner_read_bytes,
    owner_writes,
    owner_write_bytes,
    owner_readback_bytes,
    validation_owner_reads,
    validation_read_bytes,
    validation_sets,
    validation_members,
    proof_reads,
    proof_read_bytes,
    unshared_proof_bytes,
    header_read_bytes,
    name_lines_read,
    name_line_bytes,
    position_lines_read,
    position_line_bytes,
    tape_reads,
    tape_read_bytes,
    tape_writes,
    tape_write_bytes,
    tape_readback_bytes,
    replacement_overlap_bytes,
    retired_files,
    retired_bytes,
    abandoned_files,
    abandoned_bytes,
    tape_truncated_bytes,
    recovery_read_bytes,
    recovery_rollbacks,
    recovery_validations,
    carry_right,
    carry_left,
    new_leaves,
    pass_incoming,
    moves,
    records_submitted,
    recodes,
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
pub struct OwnerPin {
    pub generation: u64,
    pub name: String,
    pub digest: [u8; 32],
    pub chunks: u32,
    pub bytes: u64,
}

#[derive(Clone, Debug)]
pub struct Staged {
    pub prefix: Prefix,
    pub old: Option<OwnerPin>,
    pub new: OwnerPin,
    pub tape: Option<(u64, [u8; 32])>,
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
    owners: BTreeMap<Prefix, OwnerPin>,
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

fn pin_bytes(pin: &OwnerPin) -> u64 {
    8 + pin.name.len() as u64 + 32 + 4 + 8
}

#[derive(Clone, Debug, Serialize)]
pub struct Retained {
    pub owner_pins: usize,
    pub owners_bytes: u64,
    pub staged_present: bool,
    pub staged_bytes: u64,
    pub tape_pins: usize,
    pub tape_pins_bytes: u64,
    pub scalar_bytes: u64,
    pub total_bytes: u64,
}

impl Gate {
    pub fn fresh(dir: &Path) -> Self {
        Self(Rc::new(RefCell::new(Authority {
            dir: dir.to_path_buf(),
            owners: BTreeMap::new(),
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
    pub fn owner(&self, prefix: Prefix) -> Option<OwnerPin> {
        self.0.borrow().owners.get(&prefix).cloned()
    }
    pub fn pins(&self) -> Vec<(Prefix, OwnerPin)> {
        self.0
            .borrow()
            .owners
            .iter()
            .map(|(p, pin)| (*p, pin.clone()))
            .collect()
    }
    pub fn owners_count(&self) -> usize {
        self.0.borrow().owners.len()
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
        need(
            next <= u64::MAX / super::format::ANSWER as u64,
            "file range",
        )?;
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
    pub fn commit_staged(&self) -> Result<()> {
        let st = self.0.borrow().staged.clone().ok_or("staged")?;
        need(!st.committed, "staged")?;
        let mut a = self.0.borrow_mut();
        a.owners.insert(st.prefix, st.new.clone());
        if let Some((ordinal, seal)) = st.tape {
            a.tape_pins.insert(ordinal, seal);
            a.through = ordinal;
        }
        a.generation = st.new.generation;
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
        let owners_bytes: u64 = a.owners.values().map(|pin| 5 + pin_bytes(pin)).sum();
        let staged_bytes = a.staged.as_ref().map_or(0, |st| {
            5 + st.old.as_ref().map_or(1, |p| 1 + pin_bytes(p))
                + pin_bytes(&st.new)
                + st.tape.map_or(1, |_| 1 + 8 + 32)
                + 1
        });
        let tape_pins = a.tape_pins.len();
        let tape_pins_bytes = tape_pins as u64 * 40;
        let scalar_bytes = 27;
        Retained {
            owner_pins: a.owners.len(),
            owners_bytes,
            staged_present: a.staged.is_some(),
            staged_bytes,
            tape_pins,
            tape_pins_bytes,
            scalar_bytes,
            total_bytes: owners_bytes + staged_bytes + tape_pins_bytes + scalar_bytes,
        }
    }
}
