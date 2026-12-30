//! Trusted local gate, two immutable root slots and fenced publication.
use super::format::{Result, Root, digest, need};
use super::plan::{Plan, validate_plan};
use super::store::Meter;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interrupt {
    None,
    BeforeSelector,
    AfterSelector,
}

#[derive(Debug)]
pub struct Gate {
    selected: [u8; 32],
    slot: bool,
    policy: u64,
    allowed: bool,
    pending: bool,
    sizes: [u64; 2],
}

impl Gate {
    pub fn create(cold: &Path, root: &Root, m: &mut Meter) -> Result<Self> {
        let bytes = root.encode()?;
        let path = Self::slot_path(cold, false);
        let mut f = File::create_new(&path).map_err(|_| "home exists")?;
        f.write_all(&bytes).map_err(|_| "home write")?;
        f.sync_all().map_err(|_| "home sync")?;
        let read = fs::read(&path).map_err(|_| "home readback")?;
        need(read == bytes, "home readback")?;
        File::open(cold)
            .and_then(|d| d.sync_all())
            .map_err(|_| "home sync")?;
        m.home_write += bytes.len() as u64;
        m.home_readback += read.len() as u64;
        m.home_dir_sync += 1;
        Ok(Self {
            selected: digest(&bytes),
            slot: false,
            policy: 0,
            allowed: true,
            pending: false,
            sizes: [bytes.len() as u64, 0],
        })
    }

    pub fn selected_digest(&self) -> [u8; 32] {
        self.selected
    }

    pub fn slot(&self) -> bool {
        self.slot
    }

    pub fn policy(&self) -> u64 {
        self.policy
    }

    pub fn allowed(&self) -> bool {
        self.allowed
    }

    pub fn pending(&self) -> bool {
        self.pending
    }

    pub fn reclaimed(&mut self) {
        self.pending = false;
    }

    pub fn permit(&mut self, allowed: bool) -> Result<()> {
        self.policy = self.policy.checked_add(1).ok_or("policy wrap")?;
        self.allowed = allowed;
        Ok(())
    }

    pub fn slot_path(cold: &Path, slot: bool) -> PathBuf {
        cold.join(if slot { "root1" } else { "root0" })
    }

    pub fn temp_path(cold: &Path, slot: bool) -> PathBuf {
        cold.join(if slot { "root1.new" } else { "root0.new" })
    }

    pub fn check_bytes(&self, bytes: &[u8]) -> Result<()> {
        need(self.allowed, "denied")?;
        need(self.selected == digest(bytes), "stale-root")?;
        Ok(())
    }

    pub fn check_root(&self, root: &Root) -> Result<()> {
        self.check_bytes(&root.encode()?)
    }

    pub fn read_selected(&self, cold: &Path, m: &mut Meter) -> Result<Vec<u8>> {
        let path = Self::slot_path(cold, self.slot);
        let bytes = fs::read(&path).map_err(|_| "miss-home")?;
        m.startup_read += bytes.len() as u64;
        self.check_bytes(&bytes)?;
        Ok(bytes)
    }

    pub fn verify_selected_file(&self, cold: &Path, m: &mut Meter) -> Result<()> {
        let bytes = fs::read(Self::slot_path(cold, self.slot)).map_err(|_| "miss-home")?;
        m.startup_read += bytes.len() as u64;
        need(self.selected == digest(&bytes), "lost-root")?;
        Ok(())
    }

    pub fn publish(
        &mut self,
        cold: &Path,
        plan: &Plan,
        interrupt: Interrupt,
        m: &mut Meter,
    ) -> Result<[u8; 32]> {
        let (before, after) = (&plan.before, &plan.after);
        need(self.allowed, "denied")?;
        need(self.policy == plan.policy, "old-owner")?;
        need(!self.pending, "retirement pending")?;
        self.check_root(before)?;
        self.verify_selected_file(cold, m)?;
        before.check()?;
        after.check()?;
        let before_bytes = before.encode()?;
        let after_bytes = after.encode()?;
        need(Root::decode(&after_bytes)? == *after, "bad candidate")?;
        need(after.domain == before.domain, "wrong domain")?;
        need(
            after.page_cap == before.page_cap && after.augment_budget == before.augment_budget,
            "wrong config",
        )?;
        need(
            after.epoch == before.epoch.checked_add(1).ok_or("epoch wrap")?,
            "epoch",
        )?;
        need(after.prev == digest(&before_bytes), "predecessor")?;
        need(after.coverage() >= before.coverage(), "coverage rollback")?;
        need(after.through >= before.through, "through rollback")?;
        let mut check = Meter::default();
        let validation = validate_plan(cold, plan, &mut check);
        m.validation_read_bytes += check.blob_read_bytes;
        m.validation_page_reads += check.page_reads;
        m.validation_tape_reads += check.tape_reads;
        m.validation_correction_reads += check.correction_reads;
        validation?;
        let slot = !self.slot;
        let dest = Self::slot_path(cold, slot);
        let temp = Self::temp_path(cold, slot);
        let mut f = File::create_new(&temp).map_err(|_| "stage exists")?;
        f.write_all(&after_bytes).map_err(|_| "home write")?;
        f.sync_all().map_err(|_| "home sync")?;
        let read = fs::read(&temp).map_err(|_| "home readback")?;
        need(read == after_bytes, "home readback")?;
        m.home_readback += read.len() as u64;
        let live = m.blob_write_bytes - m.retired_bytes - m.abandoned_bytes;
        m.peak_stage_bytes = m
            .peak_stage_bytes
            .max(live + 4 + self.sizes.iter().sum::<u64>() + read.len() as u64);
        if interrupt == Interrupt::BeforeSelector {
            fs::remove_file(&temp).map_err(|_| "stage cleanup")?;
            m.abandoned_home_bytes += after_bytes.len() as u64;
            return Err("interrupted-before-selector");
        }
        fs::rename(&temp, &dest).map_err(|_| "home rename")?;
        File::open(cold)
            .and_then(|d| d.sync_all())
            .map_err(|_| "home sync")?;
        m.home_write += after_bytes.len() as u64;
        m.home_dir_sync += 1;
        self.sizes[slot as usize] = read.len() as u64;
        self.selected = digest(&after_bytes);
        self.slot = slot;
        self.pending = !plan.superseded.is_empty();
        if interrupt == Interrupt::AfterSelector {
            return Err("interrupted-after-selector");
        }
        Ok(self.selected)
    }
}
