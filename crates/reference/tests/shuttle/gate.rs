//! Fenced local permission generation and pinned selector handles.
use super::files::{Meter, Store};
use super::format::{Result, Selector, need};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

#[derive(Debug)]
struct Authority {
    dir: PathBuf,
    selected: Cell<[u8; 32]>,
    journal: Cell<Option<[u8; 32]>>,
    policy: Cell<u64>,
    allowed: Cell<bool>,
}

#[derive(Clone, Debug)]
pub struct Gate(Rc<Authority>);

impl Gate {
    pub fn fresh(dir: &Path, selected: [u8; 32]) -> Self {
        Self(Rc::new(Authority {
            dir: dir.to_path_buf(),
            selected: Cell::new(selected),
            journal: Cell::new(None),
            policy: Cell::new(0),
            allowed: Cell::new(true),
        }))
    }

    pub fn pin(&self, dir: &Path, digest: [u8; 32]) -> Result<()> {
        need(
            dir == self.0.dir && digest == self.0.selected.get(),
            "selector pin",
        )
    }

    pub fn selected(&self, digest: [u8; 32]) {
        self.0.selected.set(digest);
    }
    pub fn staged(&self) -> Option<[u8; 32]> {
        self.0.journal.get()
    }
    pub fn journal(&self, digest: Option<[u8; 32]>) {
        self.0.journal.set(digest);
    }

    pub fn policy(&self) -> u64 {
        self.0.policy.get()
    }

    pub fn allowed(&self) -> bool {
        self.0.allowed.get()
    }

    pub fn permit(&mut self, allowed: bool) -> Result<()> {
        self.0
            .policy
            .set(self.policy().checked_add(1).ok_or("policy wrap")?);
        self.0.allowed.set(allowed);
        Ok(())
    }

    pub fn revoke(&mut self) -> Result<()> {
        self.permit(false)
    }

    pub fn regrant(&mut self) -> Result<()> {
        self.permit(true)
    }

    pub fn check(&self, policy: u64) -> Result<()> {
        need(policy == self.policy(), "old-owner")?;
        need(self.allowed(), "denied")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reader {
    pub digest: [u8; 32],
    pub epoch: u64,
    pub policy: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Writer {
    pub digest: [u8; 32],
    pub epoch: u64,
    pub policy: u64,
}

impl Store {
    fn same_gate(&self, gate: &Gate) -> Result<()> {
        need(Rc::ptr_eq(&self.gate.0, &gate.0), "foreign gate")
    }
    pub fn open_reader(&self, gate: &Gate, m: &mut Meter) -> Result<Reader> {
        self.same_gate(gate)?;
        need(gate.allowed(), "denied")?;
        let (sel, digest) = self.selector(m)?;
        Ok(Reader {
            digest,
            epoch: sel.epoch,
            policy: gate.policy(),
        })
    }

    pub fn open_writer(&self, gate: &Gate, m: &mut Meter) -> Result<Writer> {
        self.same_gate(gate)?;
        need(gate.allowed(), "denied")?;
        let (sel, digest) = self.selector(m)?;
        Ok(Writer {
            digest,
            epoch: sel.epoch,
            policy: gate.policy(),
        })
    }

    pub fn check_pin(&self, gate: &Gate, pin: &Reader, m: &mut Meter) -> Result<Selector> {
        self.same_gate(gate)?;
        gate.check(pin.policy)?;
        self.ensure_clean()?;
        let (sel, digest) = self.selector(m)?;
        need(
            digest == pin.digest && sel.epoch == pin.epoch,
            "stale-selector",
        )?;
        Ok(sel)
    }

    pub fn check_writer(&self, gate: &Gate, writer: &Writer, m: &mut Meter) -> Result<Selector> {
        self.same_gate(gate)?;
        gate.check(writer.policy)?;
        self.ensure_clean()?;
        let (sel, digest) = self.selector(m)?;
        need(
            digest == writer.digest && sel.epoch == writer.epoch,
            "stale-writer",
        )?;
        Ok(sel)
    }
}
