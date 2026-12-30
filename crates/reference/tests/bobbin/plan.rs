//! Staged plan shape, precheck and mutable publication state.
use super::audit;
use super::base::{Capsule, Id, shard};
use super::codec::{self, BobbinCapsule, Front, TAPE_SECTOR};
use super::root::{
    Gate, IDENTITY_HEIGHT, Link, Meter, PathNode, RegionDesc, Result, Root, TAPE_HEIGHT,
};
use super::store::{self, BlobKind, LeaseState, Store};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof {
    Append { name: Id, capsule: BobbinCapsule },
    Flush { front: Vec<Front> },
    Relocate { region: u8 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub before: Root,
    pub after: Root,
    pub policy: u64,
    pub proof: Proof,
    pub created: Vec<u32>,
    pub superseded: Vec<u32>,
}

pub fn precheck(gate: &Gate, root: &Root, cold: &Path, plan: &Plan, m: &mut Meter) -> Result<()> {
    if gate.policy() != plan.policy || *root != plan.before {
        return Err("old-owner");
    }
    gate.check_root(&plan.before)?;
    audit::validate_plan(&plan.before, &plan.after, cold, &plan.proof, m)
}

pub struct Trial {
    pub cold: PathBuf,
    pub homes: [PathBuf; 2],
    pub gate: Gate,
    pub root: Root,
    pub store: Store,
    pub leases: Rc<RefCell<LeaseState>>,
    pub meter: Meter,
    pub outstanding: BTreeMap<u32, Plan>,
}

impl Trial {
    // Only attempts owned by this writer can release fresh files.
    // A clone loses that authority on publication or abandonment.
    pub fn issued(&self, plan: &Plan) -> Result<u32> {
        let key = *plan.created.first().ok_or("unissued plan")?;
        if self.outstanding.get(&key) != Some(plan) {
            return Err("unissued plan");
        }
        Ok(key)
    }

    fn discard(&mut self, files: &[u32]) -> Result<()> {
        for &id in files {
            let path = self.store.blob_path(id);
            let size = fs::metadata(&path).map_err(|_| "missing allocation")?.len();
            fs::remove_file(path).map_err(|_| "abandon failed")?;
            self.meter.abandoned_files += 1;
            self.meter.abandoned_bytes += size;
        }
        Ok(())
    }

    pub fn abandon(&mut self, plan: &Plan) -> Result<()> {
        let key = self.issued(plan)?;
        self.discard(&plan.created)?;
        self.outstanding.remove(&key);
        Ok(())
    }

    fn stage(&mut self, build: impl FnOnce(&mut Trial) -> Result<Plan>) -> Result<Plan> {
        if self.outstanding.len() >= 2 || self.store.writing.is_some() {
            return Err("stage budget");
        }
        self.leases.borrow_mut().ready(&mut self.meter)?;
        self.store.writing = Some(Vec::new());
        let result = build(self);
        let files = self.store.writing.take().unwrap();
        match result {
            Ok(plan) if !files.is_empty() && plan.created == files => {
                assert!(self.outstanding.insert(files[0], plan.clone()).is_none());
                Ok(plan)
            }
            other => {
                self.discard(&files)?;
                Err(other.err().unwrap_or("allocation mismatch"))
            }
        }
    }

    pub fn plan_append(&mut self, cap: Capsule) -> Result<Plan> {
        self.stage(|s| s.build_append(cap))
    }
    pub fn stage_flush(&mut self) -> Result<Plan> {
        self.stage(Self::build_flush)
    }
    pub fn plan_relocate(&mut self, region: u8) -> Result<Plan> {
        self.stage(|s| s.build_relocate(region))
    }
}

// Derive ownership only from the changing paths. The semantic check
// already requires byte-identical links to every unaffected subtree.
fn affected(cold: &Path, root: &Root, plan: &Plan, m: &mut Meter) -> Result<BTreeSet<u32>> {
    let mut files = BTreeSet::new();
    let mut path = |mut link: Link, height: u8, index: u32, region: bool| -> Result<()> {
        for level in (1..=height).rev() {
            files.insert(link.file);
            let bytes = store::read_blob(cold, link, BlobKind::Path, m, None)?;
            let node = PathNode::decode(bytes.as_slice().try_into().map_err(|_| "path width")?)?;
            let slot = (index / 4u32.pow(u32::from(level - 1))) % 4;
            let Some(next) = node.slots[slot as usize] else {
                return Ok(());
            };
            link = next;
        }
        files.insert(link.file);
        if region {
            let raw = store::read_blob(cold, link, BlobKind::Leaf, m, None)?;
            let desc = RegionDesc::decode(&raw)?;
            files.extend(desc.pages.iter().map(|p| p.file));
        }
        Ok(())
    };
    match &plan.proof {
        Proof::Append { .. } => {
            let span = codec::span(plan.after.coverage()?)?;
            for index in span.start / TAPE_SECTOR..span.end.div_ceil(TAPE_SECTOR) {
                path(root.tape, TAPE_HEIGHT, index as u32, false)?;
            }
        }
        Proof::Flush { front } => {
            for i in front
                .iter()
                .map(|f| shard(&f.name))
                .collect::<BTreeSet<_>>()
            {
                path(root.identity, IDENTITY_HEIGHT, i as u32, true)?;
            }
        }
        Proof::Relocate { region } => {
            path(root.identity, IDENTITY_HEIGHT, u32::from(*region), true)?
        }
    }
    Ok(files)
}

pub fn check_retirement(cold: &Path, plan: &Plan, m: &mut Meter) -> Result<()> {
    let mut reads = Meter::default();
    let mut touched = |root: &Root| affected(cold, root, plan, &mut reads);
    let old = touched(&plan.before)?;
    let new = touched(&plan.after)?;
    m.validation_read_bytes += reads.blob_read_bytes;
    let fresh: BTreeSet<_> = plan.created.iter().copied().collect();
    let retired: BTreeSet<_> = plan.superseded.iter().copied().collect();
    let owned: BTreeSet<_> = old.union(&fresh).copied().collect();
    if !old.is_disjoint(&fresh)
        || !new.is_subset(&owned)
        || !owned.difference(&new).copied().eq(retired.iter().copied())
    {
        return Err("retirement mismatch");
    }
    Ok(())
}
