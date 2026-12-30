//! Region compilation, staged plans, publication and relocation.
use super::audit;
use super::base::{self, Id};
use super::codec::{self, BobbinCapsule, Front, MAX_REGION_MEMBERS};
use super::plan::precheck;
pub use super::plan::{Plan, Proof, Trial};
pub use super::region::{plan_region, write_region};
use super::root::{
    Gate, IDENTITY_HEIGHT, Meter, PageDesc, PathNode, RegionDesc, Result, Root, TAPE_HEIGHT,
    admit_member, admit_positions, admit_total,
};
use super::store::{self, BlobKind, LeaseState, Store};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

impl Trial {
    pub fn new(cold: &Path, homes: [PathBuf; 2], ids: [[u8; 16]; 2]) -> Result<Self> {
        fs::create_dir_all(cold).map_err(|_| "cold dir")?;
        let mut store = Store::create(cold)?;
        let mut meter = Meter::default();
        let empty_identity = store.write_blob(
            BlobKind::Path,
            &PathNode::empty(IDENTITY_HEIGHT).encode()?,
            &mut meter,
        )?;
        let empty_tape = store.write_blob(
            BlobKind::Path,
            &PathNode::empty(TAPE_HEIGHT).encode()?,
            &mut meter,
        )?;
        let root = Root {
            ids,
            through: 0,
            front: Vec::new(),
            identity: empty_identity,
            tape: empty_tape,
        };
        let bytes = root.encode()?;
        for home in &homes {
            fs::create_dir_all(home).map_err(|_| "home dir")?;
            let path = Gate::slot_path(home, false);
            let mut f = File::create_new(&path).map_err(|_| "home exists")?;
            f.write_all(&bytes).map_err(|_| "home write")?;
            f.sync_all().map_err(|_| "home sync")?;
            let read = fs::read(&path).map_err(|_| "home readback")?;
            if read != bytes {
                return Err("home readback");
            }
            File::open(home)
                .and_then(|d| d.sync_all())
                .map_err(|_| "home sync")?;
            meter.home_write += bytes.len() as u64;
            meter.home_readback += read.len() as u64;
            meter.home_dir_sync += 1;
        }
        let gate = Gate::selected(&root);
        let leases = Rc::new(RefCell::new(LeaseState::create(cold)));
        let trial = Self {
            cold: cold.to_path_buf(),
            homes,
            gate,
            root,
            store,
            leases,
            meter,
            outstanding: BTreeMap::new(),
        };
        Ok(trial)
    }

    pub(super) fn build_append(&mut self, capsule: base::Capsule) -> Result<Plan> {
        codec::check_control(&capsule)?;
        self.gate.check_root(&self.root)?;
        let coverage = self.root.coverage()?;
        if capsule.position != coverage.checked_add(1).ok_or("position overflow")? {
            return Err("decision gap");
        }
        if self.root.front.len() >= codec::FRONT {
            return Err("front full");
        }
        admit_positions(self.root.through, coverage, 1)?;
        admit_total(self.root.through, self.root.front.len() as u64 + 1)?;
        if store::lookup_forward(&self.cold, &self.root, &capsule.name, &mut self.meter, None)?
            .is_some()
        {
            return Err("dup-member");
        }
        let region = base::shard(&capsule.name);
        let desc = store::read_region(&self.cold, &self.root, region, &mut self.meter, None)?;
        let old_members = desc.as_ref().map_or(0, |(_, d)| d.members);
        let pending = self
            .root
            .front
            .iter()
            .filter(|f| base::shard(&f.name) == region)
            .count() as u32;
        let slot = old_members.checked_add(pending).ok_or("slot overflow")?;
        admit_member(slot)?;
        let bobbin = BobbinCapsule::from_control(&capsule, region, slot);
        let tape = store::write_tape(
            &mut self.store,
            &self.root,
            capsule.position,
            bobbin,
            &mut self.meter,
        )?;
        let mut after = self.root.clone();
        after.tape = tape.root;
        after.front.push(Front {
            name: capsule.name,
            capsule: bobbin,
        });
        let work = Proof::Append {
            name: capsule.name,
            capsule: bobbin,
        };
        Ok(Plan {
            before: self.root.clone(),
            after,
            policy: self.gate.policy(),
            proof: work,
            created: tape.created,
            superseded: tape.superseded,
        })
    }

    pub fn append(&mut self, capsule: base::Capsule) -> Result<()> {
        codec::check_control(&capsule)?;
        self.gate.check_root(&self.root)?;
        let coverage = self.root.coverage()?;
        if capsule.position <= coverage {
            let found = store::lookup_forward(
                &self.cold,
                &self.root,
                &capsule.name,
                &mut self.meter,
                None,
            )?;
            return match found {
                Some((position, old)) if position == capsule.position => {
                    if old.intent != capsule.intent {
                        Err("intent")
                    } else if old == capsule {
                        Ok(())
                    } else {
                        Err("decision gap")
                    }
                }
                _ => Err("decision gap"),
            };
        }
        let plan = self.plan_append(capsule)?;
        self.finish_plan(plan)
    }

    pub(super) fn build_flush(&mut self) -> Result<Plan> {
        self.gate.check_root(&self.root)?;
        if self.root.front.is_empty() {
            return Err("empty front");
        }
        let before = self.root.clone();
        let front = before.front.clone();
        let through_old = before.through;
        let coverage = before.coverage()?;
        admit_total(coverage, 0)?;
        let mut grouped: BTreeMap<usize, Vec<(Id, u64, BobbinCapsule)>> = BTreeMap::new();
        for (i, item) in front.iter().enumerate() {
            let position = through_old
                .checked_add(i as u64 + 1)
                .ok_or("position wrap")?;
            let region = base::shard(&item.name);
            if item.capsule.region as usize != region {
                return Err("front handle");
            }
            grouped
                .entry(region)
                .or_default()
                .push((item.name, position, item.capsule));
        }
        let changed: BTreeSet<usize> = grouped.keys().copied().collect();
        for &region in &changed {
            let desc = store::read_region(&self.cold, &before, region, &mut self.meter, None)?;
            let count = desc.as_ref().map_or(0, |(_, d)| d.members);
            let additions = &grouped[&region];
            let mut running = count;
            for (name, _, cap) in additions {
                if cap.region as usize != region || cap.slot != running {
                    return Err("handle mismatch");
                }
                admit_member(running)?;
                if base::shard(name) != region {
                    return Err("front handle");
                }
                running += 1;
            }
            if running as usize > MAX_REGION_MEMBERS {
                return Err("region full");
            }
        }
        let mut identity = before.identity;
        let mut created = Vec::new();
        let mut superseded = Vec::new();
        for &region in &changed {
            let additions = &grouped[&region];
            let expected = plan_region(&self.cold, &before, region, additions, &mut self.meter)?;
            let written = write_region(&mut self.store, &expected, &mut self.meter)?;
            created.extend(written.created);
            superseded.extend(written.superseded);
            let (new_identity, path_superseded, path_created) = store::path_update(
                &mut self.store,
                identity,
                IDENTITY_HEIGHT,
                region as u32,
                written.leaf,
                &mut self.meter,
            )?;
            identity = new_identity;
            created.extend(path_created);
            superseded.extend(path_superseded);
        }
        let after = Root {
            ids: before.ids,
            through: coverage,
            front: Vec::new(),
            identity,
            tape: before.tape,
        };
        let work = Proof::Flush {
            front: front.clone(),
        };
        Ok(Plan {
            before,
            after,
            policy: self.gate.policy(),
            proof: work,
            created,
            superseded,
        })
    }

    pub(super) fn build_relocate(&mut self, region: u8) -> Result<Plan> {
        self.gate.check_root(&self.root)?;
        let region_usize = region as usize;
        if region_usize >= codec::SHARDS {
            return Err("region bound");
        }
        let before = self.root.clone();
        let Some((old_leaf, old_desc)) =
            store::read_region(&self.cold, &before, region_usize, &mut self.meter, None)?
        else {
            return Err("missing-route");
        };
        let mut new_pages = Vec::with_capacity(old_desc.pages.len());
        let mut created = Vec::new();
        let mut superseded = Vec::new();
        for old_page in &old_desc.pages {
            let entries =
                store::read_page(&self.cold, *old_page, region_usize, &mut self.meter, None)?;
            let bytes = codec::page_for(&entries, region_usize)?;
            let link = self
                .store
                .write_blob(BlobKind::Page, &bytes, &mut self.meter)?;
            created.push(link.file);
            superseded.push(old_page.file);
            new_pages.push(PageDesc {
                file: link.file,
                digest: link.digest,
            });
        }
        let desc = RegionDesc {
            id: region,
            members: old_desc.members,
            pages: new_pages,
            map: old_desc.map.clone(),
        };
        let leaf = self
            .store
            .write_blob(BlobKind::Leaf, &desc.encode()?, &mut self.meter)?;
        created.push(leaf.file);
        superseded.push(old_leaf.file);
        let (identity, path_superseded, path_created) = store::path_update(
            &mut self.store,
            before.identity,
            IDENTITY_HEIGHT,
            region as u32,
            leaf,
            &mut self.meter,
        )?;
        created.extend(path_created);
        superseded.extend(path_superseded);
        let after = Root {
            ids: before.ids,
            through: before.through,
            front: before.front.clone(),
            identity,
            tape: before.tape,
        };
        let work = Proof::Relocate { region };
        Ok(Plan {
            before,
            after,
            policy: self.gate.policy(),
            proof: work,
            created,
            superseded,
        })
    }

    pub fn publish(&mut self, plan: &Plan) -> Result<()> {
        precheck(&self.gate, &self.root, &self.cold, plan, &mut self.meter)?;
        let key = self.issued(plan)?;
        super::plan::check_retirement(&self.cold, plan, &mut self.meter)?;
        self.gate.publish(
            &plan.before,
            &plan.after,
            &[&self.homes[0], &self.homes[1]],
            &mut self.meter,
        )?;
        self.root = plan.after.clone();
        self.outstanding.remove(&key);
        self.leases
            .borrow_mut()
            .retire(&plan.superseded, &mut self.meter)
    }

    fn finish_plan(&mut self, plan: Plan) -> Result<()> {
        let result = self.publish(&plan);
        if result.is_err() && self.root == plan.before {
            self.abandon(&plan)?;
        }
        result
    }

    pub fn flush(&mut self) -> Result<()> {
        let plan = self.stage_flush()?;
        self.finish_plan(plan)
    }

    pub fn full_audit(&self, ordered: &[base::Capsule], m: &mut Meter) -> Result<()> {
        audit::validate_files(&self.root, &self.cold, ordered, m)
    }
}
