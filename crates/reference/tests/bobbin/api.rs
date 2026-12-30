//! Selected home reader, guarded in-flight answers and fenced release.
use super::base::{self, Id};
use super::root::{Gate, Meter, Result, Root};
use super::store::{Guard, LeaseState, lookup_forward, lookup_ordinal};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub struct Home {
    cold: PathBuf,
    root: Root,
    expected: [u8; 32],
    leases: Rc<RefCell<LeaseState>>,
}

pub struct Pending {
    selected: [u8; 32],
    policy: u64,
    result: Option<(u64, base::Capsule)>,
    guards: Vec<Guard>,
    leases: Rc<RefCell<LeaseState>>,
}

pub fn open(
    home: &Path,
    cold: &Path,
    gate: &Gate,
    leases: Rc<RefCell<LeaseState>>,
    m: &mut Meter,
) -> Result<Home> {
    let bytes = gate.read_selected(home, m)?;
    let root = Root::decode(&bytes)?;
    Ok(Home {
        cold: cold.to_path_buf(),
        root,
        expected: gate.selected_digest(),
        leases,
    })
}

impl Home {
    pub fn coverage(&self) -> Result<u64> {
        self.root.coverage()
    }

    pub fn through(&self) -> u64 {
        self.root.through
    }

    pub fn root(&self) -> &Root {
        &self.root
    }

    pub fn resolve_name(&self, gate: &Gate, name: Id, m: &mut Meter) -> Result<Pending> {
        if !gate.allowed() || gate.selected_digest() != self.expected {
            return Err("stale-root");
        }
        let mut guards = Vec::new();
        let result = lookup_forward(&self.cold, &self.root, &name, m, Some(&mut guards))?;
        self.pending(gate, guards, result)
    }

    pub fn ordinal(&self, gate: &Gate, position: u64, m: &mut Meter) -> Result<Pending> {
        if !gate.allowed() || gate.selected_digest() != self.expected {
            return Err("stale-root");
        }
        let mut guards = vec![];
        let (_, c) = lookup_ordinal(&self.cold, &self.root, position, m, Some(&mut guards))?;
        self.pending(gate, guards, Some((position, c)))
    }

    fn pending(
        &self,
        gate: &Gate,
        guards: Vec<Guard>,
        result: Option<(u64, base::Capsule)>,
    ) -> Result<Pending> {
        self.leases.borrow_mut().acquire(&guards)?;
        Ok(Pending {
            selected: gate.selected_digest(),
            policy: gate.policy(),
            result,
            guards,
            leases: self.leases.clone(),
        })
    }

    pub fn resolve_id(&self, gate: &Gate, side: bool, id: &str, m: &mut Meter) -> Result<Pending> {
        let name = base::map_name(id, side)?;
        self.resolve_name(gate, name, m)
    }
}

impl Pending {
    pub fn finish(
        self,
        gate: &Gate,
        intent: Option<&str>,
        m: &mut Meter,
    ) -> Result<Option<(u64, base::Capsule)>> {
        let stale = !gate.allowed()
            || gate.policy() != self.policy
            || gate.selected_digest() != self.selected;
        let live = self.guards.iter().all(Guard::live);
        self.leases.borrow_mut().release(&self.guards, m);
        if stale {
            return Err("stale");
        }
        if !live {
            return Err("lost-bytes");
        }
        if let (Some((_, cap)), Some(expected)) = (&self.result, intent)
            && cap.intent_hex() != expected
        {
            return Err("intent");
        }
        Ok(self.result)
    }
}
