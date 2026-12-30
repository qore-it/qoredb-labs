//! File-backed Rivet trial: issue, bounded relocation, corrections and publication.
use super::codec::Capsule;
use super::format::{
    self, Correction, CorrectionDesc, Entry, Front, Link, PageDesc, Result, Root, Tape, need,
};
use super::gate::{Gate, Interrupt};
use super::lookup;
use super::placement::{self, Placement};
use super::plan::{Plan, Proof, referenced};
use super::store::{self, Kind, Meter, Store};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

struct AppendInput<'a> {
    cold: &'a Path,
    before: &'a Root,
    withheld: &'a BTreeSet<u32>,
    placement: &'a Placement,
    capsule: &'a Capsule,
    tape: Tape,
}

fn assemble_append(
    input: &AppendInput<'_>,
    store: &mut Store,
    m: &mut Meter,
    created: &mut Vec<Link>,
    superseded: &mut Vec<Link>,
) -> Result<Root> {
    let AppendInput {
        cold,
        before,
        withheld,
        placement,
        capsule,
        tape,
    } = *input;
    let encoded = tape.encode();
    let span = format::tape_span(capsule.position)?;
    let mut new_tape = before.tape.clone();
    for sector in span.start / format::TAPE_SECTOR..span.end.div_ceil(format::TAPE_SECTOR) {
        let base = sector * format::TAPE_SECTOR;
        let lo = span.start.max(base);
        let hi = span.end.min(base + format::TAPE_SECTOR);
        let (mut block, old_link) = if sector < before.tape.len() {
            let link = before.tape[sector];
            let data = store::read_blob_at(cold, link, Kind::Tape, m, Some(withheld))?;
            need(data.len() == format::TAPE_SECTOR, "tape width")?;
            (data, Some(link))
        } else {
            need(sector == new_tape.len(), "tape gap")?;
            (vec![0u8; format::TAPE_SECTOR], None)
        };
        need(
            block[lo - base..hi - base].iter().all(|&byte| byte == 0),
            "tape rewrite",
        )?;
        block[lo - base..hi - base].copy_from_slice(&encoded[lo - span.start..hi - span.start]);
        let link = store.write_blob(Kind::Tape, &block, m)?;
        created.push(link);
        if let Some(old) = old_link {
            superseded.push(old);
            new_tape[sector] = link;
        } else {
            new_tape.push(link);
        }
    }

    let mut owners = BTreeSet::new();
    owners.insert(placement.chosen);
    for item in &placement.moves {
        owners.insert(item.from);
        owners.insert(item.to);
    }
    let mut touched: BTreeMap<format::Endpoint, Vec<Entry>> = BTreeMap::new();
    for owner in owners {
        let entries = placement::load_entries(cold, before, owner, Some(withheld), m)?;
        touched.insert(owner, entries);
    }

    let mut corrections: BTreeMap<u64, Correction> = BTreeMap::new();
    let mut changed_corrections = BTreeSet::new();
    for item in &placement.moves {
        let from_entries = touched.get_mut(&item.from).ok_or("move from")?;
        let at = from_entries
            .iter()
            .position(|entry| entry.ordinal == item.ordinal && entry.opposite == item.to.value)
            .ok_or("move binding")?;
        let _entry = from_entries.remove(at);
        let (sector, slot) = format::correction_address(item.ordinal)?;
        if let std::collections::btree_map::Entry::Vacant(entry) = corrections.entry(sector) {
            let mut evidence = Vec::new();
            let (corr, _) =
                lookup::read_correction(cold, before, sector, m, Some(withheld), &mut evidence)?;
            entry.insert(corr);
        }
        m.relocations += 1;
        let corr = corrections.get_mut(&sector).ok_or("correction map")?;
        if corr.present(slot) {
            let stored = corr.halves[slot];
            need(
                stored == item.from.value || stored == item.to.value,
                "correction mismatch",
            )?;
            m.repeated_moves += 1;
            if stored == item.from.value {
                m.back_moves += 1;
            }
        } else {
            corr.set(slot, item.to.value)?;
            changed_corrections.insert(sector);
            m.first_moves += 1;
        }
        let to_entries = touched.get_mut(&item.to).ok_or("move to")?;
        to_entries.push(Entry::new(item.from.value, item.ordinal)?);
    }
    let chosen_entries = touched.get_mut(&placement.chosen).ok_or("chosen page")?;
    chosen_entries.push(Entry::new(placement.opposite, capsule.position)?);

    let mut new_pages = before.pages.clone();
    for (owner, entries) in &touched {
        need(
            !entries.is_empty()
                && entries.len() <= usize::from(before.page_cap)
                && entries.len() <= format::SLOTS,
            "page capacity",
        )?;
        let token = format::page_token(*owner, entries)?;
        let bytes = format::encode_page(token, entries)?;
        let link = store.write_blob(Kind::Page, &bytes, m)?;
        created.push(link);
        let desc = PageDesc::new(*owner, token, entries.len() as u8, link)?;
        if let Some(old) = before.page(*owner) {
            superseded.push(old.link);
        }
        match new_pages.binary_search_by_key(owner, |page| page.owner) {
            Ok(index) => new_pages[index] = desc,
            Err(index) => new_pages.insert(index, desc),
        }
    }

    let mut new_corrections = before.corrections.clone();
    for sector in changed_corrections {
        let corr = corrections.get(&sector).ok_or("correction sector")?;
        let bytes = corr.encode();
        let link = store.write_blob(Kind::Correction, &bytes, m)?;
        created.push(link);
        let desc = CorrectionDesc::new(sector, link)?;
        if let Some(old) = before.correction(sector) {
            superseded.push(old.link);
        }
        match new_corrections.binary_search_by_key(&sector, |item| item.sector) {
            Ok(index) => new_corrections[index] = desc,
            Err(index) => new_corrections.insert(index, desc),
        }
    }

    let mut after = before.clone();
    after.epoch = before.epoch.checked_add(1).ok_or("epoch wrap")?;
    after.prev = format::digest(&before.encode()?);
    after.front.push(Front::new(
        capsule.position,
        capsule.scope,
        capsule.name,
        tape,
    )?);
    after.tape = new_tape;
    after.pages = new_pages;
    after.corrections = new_corrections;
    after.check()?;
    Ok(after)
}

pub struct Trial {
    pub cold: PathBuf,
    pub gate: Gate,
    pub root: Root,
    store: Store,
    pub meter: Meter,
    pub withheld: BTreeSet<u32>,
    pub spare_first: bool,
}

impl Trial {
    pub fn create(cold: &Path, page_cap: u8, augment_budget: u16) -> Result<Self> {
        let mut meter = Meter::default();
        let store = Store::create(cold, &mut meter)?;
        let root = Root::empty(page_cap, augment_budget)?;
        let gate = Gate::create(cold, &root, &mut meter)?;
        Ok(Self {
            cold: cold.to_path_buf(),
            gate,
            root,
            store,
            meter,
            withheld: BTreeSet::new(),
            spare_first: false,
        })
    }

    pub fn reopen(self) -> Result<Self> {
        let Self {
            gate,
            cold,
            mut meter,
            spare_first,
            ..
        } = self;
        let bytes = gate.read_selected(&cold, &mut meter)?;
        let root = Root::decode(&bytes)?;
        let highest = referenced(&root).last().copied().unwrap_or(0);
        let store = Store::open(&cold, highest, &mut meter)?;
        let mut trial = Self {
            cold,
            gate,
            root,
            store,
            meter,
            withheld: BTreeSet::new(),
            spare_first,
        };
        trial.recover()?;
        Ok(trial)
    }

    pub fn recover(&mut self) -> Result<()> {
        if !self.gate.pending() {
            return Ok(());
        }
        self.gate.check_root(&self.root)?;
        self.gate
            .verify_selected_file(&self.cold, &mut self.meter)?;
        let raw = fs::read(Gate::slot_path(&self.cold, !self.gate.slot()))
            .map_err(|_| "lost retirement")?;
        self.meter.startup_read += raw.len() as u64;
        need(format::digest(&raw) == self.root.prev, "stale retirement")?;
        let before = Root::decode(&raw)?;
        let active = referenced(&self.root);
        for file in referenced(&before).difference(&active) {
            let exists = self
                .store
                .blob_path(*file)
                .try_exists()
                .map_err(|_| "lost retirement")?;
            if exists {
                self.store
                    .delete_blob(*file, format::PAGE as u32, &mut self.meter, true)?;
            }
        }
        self.gate.reclaimed();
        Ok(())
    }

    pub fn authorize(&mut self) -> Result<()> {
        self.gate.check_root(&self.root)?;
        need(!self.gate.pending(), "retirement pending")?;
        self.gate.verify_selected_file(&self.cold, &mut self.meter)
    }

    pub fn coverage(&self) -> u64 {
        self.root.coverage()
    }

    pub fn withhold(&mut self, file: u32) {
        self.withheld.insert(file);
    }

    pub fn release(&mut self, file: u32) {
        self.withheld.remove(&file);
    }

    fn abandon_links(&mut self, links: &[Link]) -> Result<()> {
        let mut seen = BTreeSet::new();
        for link in links {
            if seen.insert(link.file) {
                self.store
                    .delete_blob(link.file, link.bytes, &mut self.meter, false)?;
            }
        }
        Ok(())
    }

    pub fn discard(&mut self, plan: Plan) -> Result<()> {
        self.authorize()?;
        need(plan.before == self.root, "wrong predecessor")?;
        super::plan::validate_plan(&self.cold, &plan, &mut self.meter)?;
        self.abandon_links(&plan.created)
    }

    fn retire_links(&mut self, links: &[Link], after: &Root) -> Result<()> {
        let live = referenced(after);
        let mut seen = BTreeSet::new();
        for link in links {
            if seen.insert(link.file) && !live.contains(&link.file) {
                self.store
                    .delete_blob(link.file, link.bytes, &mut self.meter, true)?;
            }
        }
        Ok(())
    }

    pub fn build_append_plan(&mut self, capsule: &Capsule) -> Result<Plan> {
        let before = self.root.clone();
        self.gate.check_root(&before)?;
        let placement = placement::plan(
            &self.cold,
            &before,
            Some(&self.withheld),
            capsule,
            self.spare_first,
            &mut self.meter,
        )?;
        let chosen = format::half(&capsule.name, placement.side)?;
        let tape = Tape::from_capsule(capsule, placement.side, chosen)?;
        let mut created = Vec::new();
        let mut superseded = Vec::new();
        let input = AppendInput {
            cold: &self.cold,
            before: &before,
            withheld: &self.withheld,
            placement: &placement,
            capsule,
            tape,
        };
        let result = assemble_append(
            &input,
            &mut self.store,
            &mut self.meter,
            &mut created,
            &mut superseded,
        );
        match result {
            Ok(after) => Ok(Plan {
                before,
                after,
                policy: self.gate.policy(),
                proof: Proof::Append(*capsule),
                created,
                superseded,
            }),
            Err(error) => {
                self.abandon_links(&created)?;
                Err(error)
            }
        }
    }

    pub fn publish_plan(&mut self, plan: Plan, interrupt: Interrupt) -> Result<()> {
        self.authorize()?;
        need(
            self.gate.policy() == plan.policy && self.root == plan.before,
            "old-owner",
        )?;
        let result = self
            .gate
            .publish(&self.cold, &plan, interrupt, &mut self.meter);
        match result {
            Ok(_) => {
                let after = plan.after.clone();
                self.root = after.clone();
                self.retire_links(&plan.superseded, &after)?;
                self.gate.reclaimed();
                Ok(())
            }
            Err("interrupted-after-selector") => {
                self.root = plan.after;
                Err("interrupted-after-selector")
            }
            Err(error) => {
                self.abandon_links(&plan.created)?;
                Err(error)
            }
        }
    }

    pub fn append(&mut self, capsule: Capsule) -> Result<u64> {
        self.append_with(capsule, Interrupt::None)
    }

    pub fn append_with(&mut self, capsule: Capsule, interrupt: Interrupt) -> Result<u64> {
        self.authorize()?;
        need(matches!(capsule.scope, 1 | 2), "capsule scope")?;
        need(
            capsule.conflict[0] <= 2 && capsule.conflict[0] & 0x80 == 0,
            "capsule conflict",
        )?;
        need(capsule.position != 0, "capsule position")?;
        let (existing, _) = lookup::forward_root(
            &self.cold,
            &self.root,
            Some(&self.withheld),
            capsule.scope,
            &capsule.name,
            &mut self.meter,
        )?;
        if let Some(hit) = existing {
            need(hit.tape.intent == capsule.intent, "intent")?;
            let stored = hit.tape.capsule(hit.name, hit.position);
            need(stored == capsule, "binding")?;
            return Ok(hit.position);
        }
        let coverage = self.root.coverage();
        need(capsule.position == coverage + 1, "position")?;
        need(self.root.front.len() < format::FRONT, "front full")?;
        format::admit_positions(self.root.through, coverage, 1)?;
        need(capsule.position <= format::MAX_POSITIONS, "position cap")?;
        need(
            super::selector::tape_sector_count(capsule.position)? <= format::MAX_TAPE_SECTORS,
            "tape cap",
        )?;
        let plan = self.build_append_plan(&capsule)?;
        self.publish_plan(plan, interrupt)?;
        Ok(capsule.position)
    }

    pub fn settle(&mut self) -> Result<()> {
        self.settle_with(Interrupt::None)
    }

    pub fn settle_with(&mut self, interrupt: Interrupt) -> Result<()> {
        self.authorize()?;
        need(!self.root.front.is_empty(), "empty front")?;
        let before = self.root.clone();
        let mut after = before.clone();
        after.epoch = before.epoch.checked_add(1).ok_or("epoch wrap")?;
        after.prev = format::digest(&before.encode()?);
        after.through = before.coverage();
        after.front.clear();
        after.check()?;
        let plan = Plan {
            before,
            after,
            policy: self.gate.policy(),
            proof: Proof::Settle,
            created: Vec::new(),
            superseded: Vec::new(),
        };
        self.publish_plan(plan, interrupt)
    }
}
