//! Serial selector, bounded front, owner flush/split and two-way lookups.
use crate::codec as shoal;
use crate::disk::{self, Interrupt, Meter};
use crate::model::{Manifest, Owner};
use crate::owner::{self, Out};
use crate::wire::{self, Answer, Entry, FRONT, Handle, Id, Result, SPLIT_AT};
use crate::{admit, tape};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
#[derive(Clone)]
pub struct Gate {
    pub selected: [u8; 32],
    pub epoch: u64,
    policy: Rc<Cell<(u64, bool)>>,
}
impl Gate {
    pub fn allowed(&self) -> bool {
        self.policy.get().1
    }
}
#[derive(Clone)]
pub struct Reader {
    digest: [u8; 32],
    epoch: u64,
    policy: u64,
}
type FlushPlan = (Vec<Owner>, Vec<Out>, BTreeMap<u64, u32>);
pub struct Trial {
    pub dir: PathBuf,
    pub manifest: Manifest,
    pub gate: Gate,
    pub meter: Meter,
    pub oracle: Meter,
    pub shared: bool,
    recovering: bool,
    pub withheld: BTreeSet<u64>,
}
impl Trial {
    pub fn create(dir: &Path, shared: bool, domain: [u8; 32]) -> Result<Self> {
        std::fs::create_dir(dir).map_err(|_| "create trial")?;
        std::fs::create_dir(dir.join("pages")).map_err(|_| "create pages")?;
        std::fs::write(disk::tape_path(dir), []).map_err(|_| "create tape")?;
        std::fs::write(dir.join("alloc"), 1u64.to_le_bytes()).map_err(|_| "create alloc")?;
        let mut meter = Meter::default();
        meter.alloc_writes += 1;
        meter.alloc_write_bytes += 8;
        meter.metadata_write_bytes += 8;
        let manifest = Manifest::empty(domain);
        disk::write_slot(dir, 1, &manifest, &mut meter)?;
        disk::write_pointer(dir, &manifest, &mut meter)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            gate: Gate {
                selected: disk::sha(&manifest.encode()),
                epoch: manifest.epoch,
                policy: Rc::new(Cell::new((0, true))),
            },
            manifest,
            meter,
            oracle: Meter::default(),
            shared,
            recovering: false,
            withheld: BTreeSet::new(),
        })
    }
    pub fn open(dir: &Path, shared: bool, gate: Gate) -> Result<Self> {
        let (manifest, meter) = disk::load(dir, &gate)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            manifest,
            gate,
            meter,
            oracle: Meter::default(),
            shared,
            recovering: false,
            withheld: BTreeSet::new(),
        })
    }
    pub fn reader(&self) -> Reader {
        Reader {
            digest: self.gate.selected,
            epoch: self.gate.epoch,
            policy: self.gate.policy.get().0,
        }
    }
    pub fn permit(&mut self, allowed: bool) {
        let epoch = self
            .gate
            .policy
            .get()
            .0
            .checked_add(1)
            .expect("permission generation");
        self.gate.policy.set((epoch, allowed));
    }
    fn check_reader(&mut self, reader: &Reader) -> Result<()> {
        need!(self.gate.allowed(), "denied");
        need!(!self.recovering, "reopen");
        need!(
            reader.digest == self.gate.selected
                && reader.epoch == self.manifest.epoch
                && reader.policy == self.gate.policy.get().0,
            "stale"
        );
        disk::selected(
            &self.dir,
            self.gate.selected,
            self.gate.epoch,
            &mut self.meter,
        )?;
        Ok(())
    }
    fn authorize(&mut self) -> Result<()> {
        self.check_reader(&self.reader())?;
        need!(
            disk::sha(&self.manifest.encode()) == self.gate.selected,
            "stale owner"
        );
        Ok(())
    }

    fn install(&mut self, mut next: Manifest, interrupt: Interrupt) -> Result<()> {
        self.recovering = true;
        let before = &self.manifest;
        next.retired = disk::live_pages(before)
            .difference(&disk::live_pages(&next))
            .copied()
            .collect();
        let result = disk::publish(&self.dir, before, &next, interrupt, &mut self.meter);
        if result.is_ok() || result == Err("interrupted-after-selector") {
            self.gate.epoch = next.epoch;
            self.gate.selected = disk::sha(&next.encode());
        }
        result?;
        let old = std::mem::replace(&mut self.manifest, next);
        disk::retire_pages(&self.dir, &old, &self.manifest, &mut self.meter)?;
        self.recovering = false;
        Ok(())
    }
    fn prefix_for(&self, y: u128) -> Result<(u8, u64)> {
        let width = if self.manifest.split_at == 0 { 32 } else { 37 };
        Ok((width, wire::prefix(y, width)?))
    }
    fn read_page(&mut self, page: u64) -> Result<wire::Page> {
        disk::read_page(
            &self.dir,
            &self.manifest,
            page,
            &self.withheld,
            &mut self.meter,
        )
    }
    fn slot_entry(&mut self, width: u8, prefix: u64, rank: u32) -> Result<Entry> {
        let owner = self
            .manifest
            .find_owner(width, prefix)
            .cloned()
            .ok_or("missing owner")?;
        let (si, local) = owner.rank(rank)?;
        let s = &owner.slices[si];
        let page = self.read_page(s.page)?;
        page.entries
            .get(usize::from(s.offset) + local)
            .copied()
            .ok_or("page pointer")
    }
    fn address(&mut self, ordinal: u64) -> Result<(Answer, u8, u64, u32)> {
        need!(
            ordinal > 0 && ordinal <= self.manifest.through,
            "ordinal range"
        );
        let answer = tape::answer(&self.dir, &self.manifest, ordinal, &mut self.meter)?;
        let wide = self.manifest.split_at > 0 && ordinal > self.manifest.split_at;
        let (prefix, width, rank) = match Handle::decode(&answer.handle, wide)? {
            Handle::New { prefix, rank } if wide => (prefix, 37, rank),
            Handle::Old { prefix, rank } if !wide && self.manifest.split_at > 0 => {
                let parent = self
                    .manifest
                    .owner(32, u64::from(prefix))
                    .and_then(|o| o.legacy.as_ref())
                    .ok_or("missing owner")?;
                let (q, nr) = parent.old_to_new(rank)?;
                (q, 37, nr)
            }
            Handle::Old { prefix, rank } if !wide => (u64::from(prefix), 32, rank),
            _ => return Err("handle phase"),
        };
        Ok((answer, width, prefix, rank))
    }
    fn resolve_published(&mut self, ordinal: u64) -> Result<shoal::Capsule> {
        let (answer, width, prefix, rank) = self.address(ordinal)?;
        let entry = self.slot_entry(width, prefix, rank)?;
        need!(entry.ordinal == ordinal, "ordinal binding");
        let y = wire::full(prefix, width, &entry.rem)?;
        answer.capsule(wire::unpermute(&y.to_be_bytes()), ordinal)
    }
    pub fn lookup_ordinal(&mut self, reader: &Reader, ordinal: u64) -> Result<shoal::Capsule> {
        self.check_reader(reader)?;
        if ordinal <= self.manifest.through {
            return self.resolve_published(ordinal);
        }
        let at =
            usize::try_from(ordinal - self.manifest.through - 1).map_err(|_| "ordinal range")?;
        let cap = self.manifest.front.get(at).ok_or("ordinal range")?;
        need!(cap.position == ordinal, "ordinal binding");
        Ok(*cap)
    }
    pub fn lookup_id(&mut self, reader: &Reader, id: &Id) -> Result<Option<shoal::Capsule>> {
        self.check_reader(reader)?;
        if let Some(c) = self.manifest.front.iter().find(|c| c.name == *id) {
            return Ok(Some(*c));
        }
        let target = u128::from_be_bytes(wire::permute(id));
        let (width, prefix) = self.prefix_for(target)?;
        if let Some(owner) = self.manifest.find_owner(width, prefix).cloned() {
            let mut at = 0;
            for s in &owner.slices {
                let page = self.read_page(s.page)?;
                let start = usize::from(s.offset);
                for entry in &page.entries[start..start + usize::from(s.len)] {
                    if wire::full(owner.prefix, owner.width, &entry.rem)? == target {
                        let (answer, w, p, r) = self.address(entry.ordinal)?;
                        need!((w, p, r) == (width, prefix, at), "binding");
                        return Ok(Some(answer.capsule(*id, entry.ordinal)?));
                    }
                    at += 1;
                }
            }
        }
        Ok(None)
    }
    fn pending_owner_count(&self, width: u8, prefix: u64) -> usize {
        self.manifest
            .front
            .iter()
            .filter(|c| {
                let y = u128::from_be_bytes(wire::permute(&c.name));
                self.prefix_for(y)
                    .is_ok_and(|(w, p)| w == width && p == prefix)
            })
            .count()
    }
    pub fn append(&mut self, capsule: shoal::Capsule) -> Result<u64> {
        self.authorize()?;
        need!(
            shoal::Capsule::decode(&capsule.encode())? == capsule && capsule.conflict[0] <= 2,
            "capsule"
        );
        let y = u128::from_be_bytes(wire::permute(&capsule.name));
        let (width, prefix) = self.prefix_for(y)?;
        if let Some(old) = self.lookup_id(&self.reader(), &capsule.name)? {
            need!(old.intent == capsule.intent, "intent");
            need!(old == capsule, "binding");
            return Ok(old.position);
        }
        need!(capsule.position == self.manifest.coverage() + 1, "position");
        need!(self.manifest.front.len() < FRONT, "front full");
        need!(capsule.position <= wire::LIMIT, "trial limit");
        need!(
            self.manifest.split_at != 0 || capsule.position <= SPLIT_AT,
            "split required"
        );
        wire::admit_positions(self.manifest.through, self.manifest.coverage(), 1)?;
        let old_total = self
            .manifest
            .find_owner(width, prefix)
            .map_or(0, |o| o.total());
        owner::check_capacity(old_total, self.pending_owner_count(width, prefix) + 1)?;
        let mut new = self.manifest.clone();
        new.front.push(capsule);
        new.epoch = new.epoch.checked_add(1).ok_or("epoch")?;
        self.install(new, Interrupt::None)?;
        Ok(capsule.position)
    }
    fn flush_owners(&mut self, before: &Manifest, caps: &[shoal::Capsule]) -> Result<FlushPlan> {
        let mut groups: BTreeMap<(u8, u64), Vec<shoal::Capsule>> = BTreeMap::new();
        for cap in caps {
            let y = u128::from_be_bytes(wire::permute(&cap.name));
            let width = if before.split_at == 0 { 32 } else { 37 };
            groups
                .entry((width, wire::prefix(y, width)?))
                .or_default()
                .push(*cap);
        }
        let mut replacements: BTreeMap<(u8, u64), Owner> = BTreeMap::new();
        let mut ranks = BTreeMap::new();
        let mut pending: Vec<((u8, u64), usize, Vec<Entry>)> = Vec::new();
        for (key, list) in &groups {
            let existing = before.find_owner(key.0, key.1);
            let old_total = existing.map_or(0, |o| o.total());
            for (index, cap) in list.iter().enumerate() {
                ranks.insert(cap.position, (old_total + index) as u32);
            }
            let (updated, outs) = owner::plan_owner(
                before,
                &self.dir,
                existing,
                *key,
                list,
                &self.withheld,
                &mut self.meter,
            )?;
            pending.extend(
                outs.into_iter()
                    .map(|(slice, entries)| (*key, slice, entries)),
            );
            replacements.insert(*key, updated);
        }
        let mut owners = Vec::new();
        for owner in before.owners.iter().cloned() {
            let key = (owner.width, owner.prefix);
            owners.push(replacements.remove(&key).unwrap_or(owner));
        }
        for (key, owner) in replacements {
            let pos = owners
                .iter()
                .position(|o| (o.width, o.prefix) > key)
                .unwrap_or(owners.len());
            owners.insert(pos, owner);
        }
        let mut outs = Vec::with_capacity(pending.len());
        for (key, slice, entries) in pending {
            let owner = owners
                .iter()
                .position(|o| (o.width, o.prefix) == key)
                .ok_or("owner placement")?;
            outs.push(Out {
                owner,
                slice,
                entries,
            });
        }
        Ok((owners, outs, ranks))
    }
    pub fn flush(&mut self, interrupt: Interrupt) -> Result<()> {
        self.authorize()?;
        need!(!self.manifest.front.is_empty(), "empty front");
        let before = self.manifest.clone();
        let mut new = self.manifest.clone();
        new.epoch = new.epoch.checked_add(1).ok_or("epoch")?;
        let caps = std::mem::take(&mut new.front);
        let (mut owners, mut outs, ranks) = self.flush_owners(&before, &caps)?;
        self.begin_write(outs.len())?;
        owner::pack_and_seal(
            &self.dir,
            self.shared,
            &mut outs,
            &mut owners,
            &mut self.meter,
        )?;
        new.owners = owners;
        new.next_page = disk::read_alloc(&self.dir)?;
        new.through = before.through + caps.len() as u64;
        let mut tape = Vec::new();
        for cap in &caps {
            let y = u128::from_be_bytes(wire::permute(&cap.name));
            let rank = *ranks.get(&cap.position).ok_or("rank")?;
            let handle = if before.split_at == 0 {
                Handle::Old {
                    prefix: wire::prefix(y, 32)? as u32,
                    rank,
                }
            } else {
                Handle::New {
                    prefix: wire::prefix(y, 37)?,
                    rank,
                }
            };
            tape.extend_from_slice(&Answer::from_capsule(cap, handle.encode()?).encode());
        }
        tape::append(&self.dir, &before, &mut new, &tape, &mut self.meter)?;
        admit::flush(&self.dir, &before, &new, &self.withheld, &mut self.meter)?;
        self.install(new, interrupt)
    }
    fn begin_write(&mut self, outputs: usize) -> Result<()> {
        let first = disk::read_alloc(&self.dir)?;
        let end = first.checked_add(outputs as u64).ok_or("page alloc")?;
        need!(
            first >= self.manifest.next_page
                && end - self.manifest.next_page <= 2 * wire::MAX_ROUTES as u64,
            "cleanup budget"
        );
        self.recovering = true;
        Ok(())
    }
    pub fn split(&mut self) -> Result<()> {
        self.authorize()?;
        need!(
            self.manifest.split_at == 0
                && self.manifest.front.is_empty()
                && self.manifest.through == SPLIT_AT,
            "split precondition"
        );
        let before = self.manifest.clone();
        let mut new = before.clone();
        new.epoch = new.epoch.checked_add(1).ok_or("epoch")?;
        let (mut owners, mut outs) =
            owner::split_owners(&before, &self.dir, &self.withheld, &mut self.meter)?;
        self.begin_write(outs.len())?;
        owner::pack_and_seal(
            &self.dir,
            self.shared,
            &mut outs,
            &mut owners,
            &mut self.meter,
        )?;
        new.owners = owners;
        new.next_page = disk::read_alloc(&self.dir)?;
        new.split_at = SPLIT_AT;
        let tape = std::fs::read(disk::tape_path(&self.dir)).map_err(|_| "missing-tape")?;
        self.meter.tape_reads += 1;
        self.meter.tape_read_bytes += tape.len() as u64;
        let cut = SPLIT_AT as usize * wire::ANSWER;
        need!(tape.len() >= cut, "tape cut");
        new.old_tape = disk::sha(&tape[..cut]);
        admit::split(&self.dir, &before, &new, &self.withheld, &mut self.meter)?;
        self.install(new, Interrupt::None)
    }
}
