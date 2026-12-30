//! Sealed pages, mutable membership root and bounded staged region updates.
use super::access::{Home, LeafMembers, collect_region_leaves, lookup, read_recent};
use super::codec::{Capsule, FRONT, Id, PERM_SLOTS, RECENT_SLOTS, Result, SECTOR};
use super::install;
use super::map::Map;
use super::root::{Gate, Meter, PageDesc, RecentDesc, Root, admit_positions, digest, page_path};
use super::route::{RegionRoute, Target, region_of};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

fn next_page(cold: &Path, m: &mut Meter) -> Result<u32> {
    let path = cold.join("next");
    let raw = fs::read(&path).map_err(|_| "counter missing")?;
    m.counter_read += raw.len() as u64;
    let next = u32::from_le_bytes(raw.try_into().map_err(|_| "counter length")?);
    let successor = next.checked_add(1).ok_or("page span")?;
    let f = File::options()
        .write(true)
        .open(&path)
        .map_err(|_| "counter open")?;
    f.write_all_at(&successor.to_le_bytes(), 0)
        .and_then(|()| f.sync_all())
        .map_err(|_| "counter update")?;
    m.counter_write += 4;
    Ok(next)
}

fn write_page_file(cold: &Path, raw: &[u8; SECTOR], m: &mut Meter) -> Result<(u32, [u8; 32])> {
    let page = next_page(cold, m)?;
    let path = page_path(cold, page);
    let mut f = File::create_new(&path).map_err(|_| "page exists")?;
    let dir = cold.join("pages");
    if f.write_all(raw)
        .and_then(|_| f.sync_all())
        .and_then(|_| File::open(&dir)?.sync_all())
        .is_err()
    {
        fs::remove_file(path)
            .and_then(|_| File::open(&dir)?.sync_all())
            .map_err(|_| "partial cleanup")?;
        return Err("page write");
    }
    m.page_write_sectors += 1;
    m.page_write_calls += 1;
    m.peak_live_pages = m
        .peak_live_pages
        .max(m.page_write_sectors - m.retired_pages - m.abandoned_pages);
    Ok((page, digest(raw)))
}

fn page_referenced(root: &Root, page: u32) -> bool {
    root.recent.iter().any(|d| d.page == page) || root.perm.iter().any(|d| d.page == page)
}

fn remove_page(
    cold: &Path,
    selected: &Root,
    page: u32,
    expected: [u8; 32],
    m: &mut Meter,
    abandoned: bool,
) -> Result<()> {
    if page_referenced(selected, page) {
        return Err("live page");
    }
    let path = page_path(cold, page);
    let raw = fs::read(&path).map_err(|_| "missing retirement")?;
    m.cleanup_read += raw.len() as u64;
    if digest(&raw) != expected {
        return Err("retirement identity");
    }
    fs::remove_file(&path).map_err(|_| "unlink")?;
    File::open(cold.join("pages"))
        .and_then(|dir| dir.sync_all())
        .map_err(|_| "retirement sync")?;
    if abandoned {
        m.abandoned_pages += 1;
        m.abandoned_bytes += raw.len() as u64;
    } else {
        m.retired_pages += 1;
        m.retired_bytes += raw.len() as u64;
    }
    Ok(())
}

fn compose_region(id: u8, leaves: &[LeafMembers]) -> Result<RegionRoute> {
    let targets: Vec<Target> = leaves.iter().map(|l| l.target.clone()).collect();
    let members: Vec<Vec<Id>> = leaves
        .iter()
        .map(|l| l.members.iter().map(|(name, _)| *name).collect())
        .collect();
    Ok(RegionRoute::compose(id, &targets, &members, true)?.0)
}

#[derive(Clone)]
pub struct Plan {
    pub before: Root,
    pub after: Root,
    pub policy: u64,
    pub written: Vec<(u32, [u8; 32])>,
}

pub struct Trial<'a> {
    pub cold: &'a Path,
    pub homes: [PathBuf; 2],
    pub gate: Gate,
    pub root: Root,
    pub meter: Meter,
}

impl<'a> Trial<'a> {
    pub fn open(&mut self, home: &Path) -> Result<Home> {
        Home::open(home, &self.gate, &mut self.meter)
    }

    pub fn append(&mut self, c: Capsule) -> Result<()> {
        self.gate.check_root(&self.root)?;
        let coverage = self.root.coverage()?;
        if c.position <= coverage {
            let previous = lookup(&self.root, self.cold, &c.name, &mut self.meter)?;
            return match previous {
                Some((pos, capsule)) if pos == c.position && capsule == c => Ok(()),
                Some((pos, capsule))
                    if pos == c.position
                        && capsule.name == c.name
                        && capsule.intent != c.intent =>
                {
                    Err("intent")
                }
                _ => Err("decision gap"),
            };
        }
        if Some(c.position) != coverage.checked_add(1) {
            return Err("decision gap");
        }
        let room = RECENT_SLOTS - (self.root.through % RECENT_SLOTS as u64) as usize;
        if self.root.front.len() >= FRONT.min(room) {
            return Err("front full");
        }
        admit_positions(self.root.through, coverage, 1)?;
        Capsule::decode(&c.encode())?;
        if lookup(&self.root, self.cold, &c.name, &mut self.meter)?.is_some() {
            return Err("duplicate name");
        }
        let mut next = self.root.clone();
        install::append_checked(self.cold, &self.root, &mut next, &c, &mut self.meter)?;
        next.front.push(c);
        let homes = [self.homes[0].as_path(), self.homes[1].as_path()];
        self.gate
            .publish(&self.root, &next, &homes, &mut self.meter)?;
        self.root = next;
        Ok(())
    }

    pub fn stage_flush(&mut self) -> Result<Plan> {
        self.gate.check_root(&self.root)?;
        if self.root.front.is_empty() {
            return Err("empty-front");
        }
        let front = self.root.front.clone();
        let mut after = self.root.clone();
        let (idx, base, old_names, old_desc) = match self.root.recent.last() {
            Some(last) => {
                let (page, _) = read_recent(self.cold, last, &mut self.meter)?;
                self.meter.rebuild_input_bytes += SECTOR as u64;
                if page.names.len() < RECENT_SLOTS {
                    (
                        self.root.recent.len() - 1,
                        last.base,
                        page.names,
                        Some(last.clone()),
                    )
                } else {
                    (self.root.recent.len(), self.root.through, Vec::new(), None)
                }
            }
            None => (0, self.root.through, Vec::new(), None),
        };
        let offset = old_names.len();
        let mut names = old_names;
        names.extend(front.iter().map(|c| c.name));
        if names.len() > RECENT_SLOTS {
            return Err("recent overflow");
        }
        let raw = super::codec::RecentPage::new(names)?.encode();
        after.through = self
            .root
            .through
            .checked_add(front.len() as u64)
            .ok_or("through wrap")?;
        after.front.clear();
        let mut affected: BTreeMap<u8, Vec<(Id, u64)>> = BTreeMap::new();
        for (i, cap) in front.iter().enumerate() {
            let ordinal = base + offset as u64 + i as u64 + 1;
            affected
                .entry(region_of(&cap.name))
                .or_default()
                .push((cap.name, ordinal));
        }
        for (region, added) in affected {
            let mut leaves = collect_region_leaves(&self.root, self.cold, region, &mut self.meter)?;
            let target = Target::Recent {
                page: u16::try_from(base / RECENT_SLOTS as u64).map_err(|_| "page width")?,
            };
            if let Some(leaf) = leaves.iter_mut().find(|l| l.target == target) {
                leaf.members.extend(added);
            } else {
                leaves.push(LeafMembers {
                    target,
                    members: added,
                });
            }
            let route = compose_region(region, &leaves)?;
            if let Some(slot) = after.regions.iter_mut().find(|r| r.id == region) {
                *slot = route;
            } else {
                after.regions.push(route);
                after.regions.sort_by_key(|r| r.id);
                after.empty &= !(1 << region);
            }
            self.meter.region_rebuilds += 1;
        }
        let (page, digest) = write_page_file(self.cold, &raw, &mut self.meter)?;
        let desc = RecentDesc { page, digest, base };
        let written = vec![(page, digest)];
        if old_desc.is_none() {
            after.recent.push(desc);
        } else {
            after.recent[idx] = desc;
        }
        Ok(Plan {
            before: self.root.clone(),
            after,
            policy: self.gate.policy(),
            written,
        })
    }

    pub fn stage_settle(&mut self, batch: &[Id]) -> Result<Plan> {
        self.gate.check_root(&self.root)?;
        if !self.root.front.is_empty() {
            return Err("front pending");
        }
        let Some(first) = batch.first() else {
            return Err("empty batch");
        };
        let region = region_of(first);
        let mut unique = BTreeSet::new();
        for name in batch {
            if region_of(name) != region {
                return Err("mixed region");
            }
            if !unique.insert(*name) {
                return Err("duplicate batch");
            }
        }
        let mut leaves = collect_region_leaves(&self.root, self.cold, region, &mut self.meter)?;
        let mut ordinals = BTreeMap::new();
        for leaf in &leaves {
            for (name, ordinal) in &leaf.members {
                ordinals.insert(*name, (*ordinal, leaf.target.clone()));
            }
        }
        let mut chosen = Vec::with_capacity(batch.len());
        for name in batch {
            let Some((ordinal, target)) = ordinals.get(name) else {
                return Err("missing member");
            };
            if !matches!(target, Target::Recent { .. }) {
                return Err("already settled");
            }
            chosen.push((*name, *ordinal));
        }
        let mut after = self.root.clone();
        let first_perm = after.perm.len();
        let chunks = chosen
            .chunks(PERM_SLOTS)
            .map(|c| Ok(super::codec::PermPage::new(c.to_vec())?.encode()))
            .collect::<Result<Vec<_>>>()?;
        let logical: Vec<u32> = (0..chunks.len()).map(|i| (first_perm + i) as u32).collect();
        let pilot = if logical.len() > 1 {
            let mut items = Vec::new();
            for (local, chunk) in chosen.chunks(PERM_SLOTS).enumerate() {
                for (name, _) in chunk {
                    items.push((name.to_vec(), local as u8));
                }
            }
            let map = Map::build(&items, logical.len() as u8).map_err(|_| "pilot build")?;
            if items.iter().any(|(key, label)| map.get(key) != *label) {
                return Err("pilot route");
            }
            map.encode()
        } else {
            Vec::new()
        };
        let target = Target::Perm {
            pages: logical,
            pilot,
        };
        for leaf in &mut leaves {
            leaf.members.retain(|(name, _)| !unique.contains(name));
        }
        leaves.retain(|l| !l.members.is_empty());
        leaves.push(LeafMembers {
            target,
            members: chosen,
        });
        let route = compose_region(region, &leaves)?;
        if let Some(slot) = after.regions.iter_mut().find(|r| r.id == region) {
            *slot = route;
        } else {
            return Err("missing region");
        }
        self.meter.region_rebuilds += 1;
        // No renumbering of another region's recent labels on withdrawal.
        let still_needed = after
            .regions
            .iter()
            .flat_map(RegionRoute::leaves)
            .filter_map(|t| match t {
                Target::Recent { page } => Some(u64::from(page) * RECENT_SLOTS as u64),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        after.recent.retain(|d| {
            still_needed.contains(&d.base) || after.through - d.base < RECENT_SLOTS as u64
        });
        let mut written = Vec::new();
        for raw in chunks {
            match write_page_file(self.cold, &raw, &mut self.meter) {
                Ok((page, digest)) => {
                    after.perm.push(PageDesc { page, digest });
                    written.push((page, digest));
                }
                Err(e) => {
                    for (page, digest) in written {
                        remove_page(self.cold, &self.root, page, digest, &mut self.meter, true)?;
                    }
                    return Err(e);
                }
            }
        }
        Ok(Plan {
            before: self.root.clone(),
            after,
            policy: self.gate.policy(),
            written,
        })
    }

    pub fn publish(&mut self, plan: Plan) -> Result<()> {
        if !self.gate.allowed()
            || self.gate.policy() != plan.policy
            || self.gate.check_root(&plan.before).is_err()
        {
            return Err("old-owner");
        }
        install::validate_transition(&plan.before, &plan.after, self.cold, &mut self.meter)?;
        let homes = [self.homes[0].as_path(), self.homes[1].as_path()];
        self.gate
            .publish(&plan.before, &plan.after, &homes, &mut self.meter)?;
        self.root = plan.after;
        for old in &plan.before.recent {
            if !page_referenced(&self.root, old.page) {
                remove_page(
                    self.cold,
                    &self.root,
                    old.page,
                    old.digest,
                    &mut self.meter,
                    false,
                )?;
            }
        }
        Ok(())
    }

    pub fn abandon(&mut self, plan: &Plan) -> Result<()> {
        self.gate.check_root(&self.root)?;
        for &(page, dg) in &plan.written {
            remove_page(self.cold, &self.root, page, dg, &mut self.meter, true)?;
        }
        Ok(())
    }

    fn commit(&mut self, plan: Plan) -> Result<()> {
        let result = self.publish(plan.clone());
        if result.is_err() && self.gate.check_root(&plan.before).is_ok() {
            self.abandon(&plan)?;
        }
        result
    }

    pub fn flush(&mut self) -> Result<()> {
        let plan = self.stage_flush()?;
        self.commit(plan)
    }

    pub fn settle(&mut self, batch: &[Id]) -> Result<()> {
        let plan = self.stage_settle(batch)?;
        self.commit(plan)
    }
}
