//! CURRENT is the only commit point. PENDING names loose files and, in
//! paired mode, commits to the selected generation's changed index paths.
use super::disk::{self, digest};
use super::{Blob, Disk, Error, Head, Lane, Result, StoreId, add, banks};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeSet;
use std::fs;

const CONTROL: usize = 16 << 20;
pub(super) const MAX_FILES: usize = 16_384;
pub(super) const MAX_STAGE: u64 = 96 << 20;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    domain: StoreId,
    revision: u64,
    prior: String,
    next: String,
    added: Vec<Blob>,
    retired: Vec<Blob>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    banks: Option<banks::Plan>,
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(value)?;
    if bytes.len() > CONTROL - 64 {
        return Err(Error::Limit("control size"));
    }
    let checksum = digest(&bytes);
    bytes.extend(checksum.as_bytes());
    Ok(bytes)
}

impl Journal {
    fn check(&self) -> Result<()> {
        if (self.added.is_empty() && self.banks.is_none())
            || self.added.len() + self.retired.len() > MAX_FILES
            || self.prior == self.next
        {
            return Err(Error::Corrupt("invalid journal size or roots"));
        }
        let mut paths = BTreeSet::new();
        let mut total = 0;
        if let Some(plan) = &self.banks {
            plan.validate()?;
            if self.added.len() + self.retired.len() + plan.count as usize + plan.reused() as usize
                > MAX_FILES
            {
                return Err(Error::Corrupt("journal page count"));
            }
            total = plan.bytes;
        }
        for (pins, staging) in [(&self.added, true), (&self.retired, false)] {
            for pin in pins {
                pin.validate()?;
                if pin.revision > self.revision
                    || (self.banks.is_some() && pin.lane == Lane::Index)
                    || (pin.revision == self.revision) != staging
                    || !paths.insert((pin.lane, pin.revision, pin.id))
                {
                    return Err(Error::Corrupt("journal overlap or generation"));
                }
                if staging {
                    total = add(total, pin.bytes)?;
                }
            }
        }
        if total > MAX_STAGE {
            return Err(Error::Limit("publication bytes"));
        }
        Ok(())
    }
}

pub(super) fn boundary(name: &str) {
    #[cfg(test)]
    super::crash::stop(name);
    #[cfg(not(test))]
    let _ = name;
}

impl Disk {
    fn control<T: DeserializeOwned>(&mut self, name: &str) -> Result<T> {
        let raw = disk::read_file(&self.layout.home.join(name), CONTROL)?;
        self.work.control_read_bytes += raw.len() as u64;
        let (data, seal) = raw.split_at(
            raw.len()
                .checked_sub(64)
                .ok_or(Error::Corrupt("short control"))?,
        );
        if digest(data).as_bytes() != seal {
            return Err(Error::Corrupt("control seal"));
        }
        Ok(serde_json::from_slice(data)?)
    }

    fn replace(&mut self, name: &str, value: &impl Serialize) -> Result<()> {
        let temp = self.layout.home.join("NEW");
        let raw = encode(value)?;
        disk::create_file(&temp, &raw)?;
        self.work.control_syncs += 1;
        self.work.control_write_bytes += raw.len() as u64;
        if disk::read_file(&temp, CONTROL)? != raw {
            return Err(Error::Corrupt("control readback"));
        }
        self.work.readback_bytes += raw.len() as u64;
        fs::rename(&temp, self.layout.home.join(name))?;
        if name == "CURRENT" {
            boundary("renamed");
        }
        self.sync_home()
    }

    pub fn initialize(&mut self, head: &Head) -> Result<()> {
        self.replace("CURRENT", head)
    }

    fn clean(&mut self, files: &[Blob]) -> Result<()> {
        let mut lanes = BTreeSet::new();
        for pin in files {
            self.discard(&pin.path(&self.layout))?;
            boundary("retiring");
            lanes.insert(pin.lane);
        }
        for lane in lanes {
            self.sync_lane(lane)?;
        }
        disk::remove(&self.layout.home.join("PENDING"))?;
        self.sync_home()
    }

    pub fn publish(
        &mut self,
        old: &Head,
        next: &Head,
        writes: &[(Blob, Vec<u8>)],
        retired: Vec<Blob>,
        history: &banks::History,
    ) -> Result<()> {
        banks::check_layout(next)?;
        if next.index != old.index {
            return Err(Error::Corrupt("index mode changed"));
        }
        let paired = next.index.banked();
        let banks = paired
            .then(|| banks::Plan::prepare(old, next, writes, &retired))
            .transpose()?;
        let loose = |p: &Blob| !paired || p.lane != Lane::Index;
        let old_pages = retired.iter().filter(|p| p.lane == Lane::Index);
        let retire_pages = old_pages.clone().count() as u64;
        let retired_size = old_pages.map(|p| p.bytes).sum::<u64>();
        let journal = Journal {
            domain: old.domain,
            revision: next.revision,
            prior: digest(&encode(old)?),
            next: digest(&encode(next)?),
            added: writes
                .iter()
                .filter(|(p, _)| loose(p))
                .map(|(p, _)| p.clone())
                .collect(),
            retired: retired.into_iter().filter(loose).collect(),
            banks,
        };
        journal.check()?;
        let current: Head = self.control("CURRENT")?;
        if digest(&encode(&current)?) != journal.prior
            || old.domain != next.domain
            || add(old.revision, 1)? != next.revision
            || self.layout.home.join("PENDING").try_exists()?
        {
            return Err(Error::Corrupt("stale publication"));
        }
        for pin in &journal.added {
            if pin.path(&self.layout).try_exists()? {
                return Err(Error::Corrupt("occupied object name"));
            }
        }
        if let Some(plan) = &journal.banks {
            plan.preflight(&self.layout)?;
        }
        self.replace("PENDING", &journal)?;
        boundary("planned");
        let mut lanes = BTreeSet::new();
        for (pin, raw) in writes {
            if !loose(pin) {
                continue;
            }
            self.write(pin, raw)?;
            lanes.insert(pin.lane);
            boundary("partial");
        }
        for lane in lanes {
            self.sync_lane(lane)?;
        }
        if let Some(plan) = &journal.banks {
            plan.install(self, writes, history)?;
        }
        #[cfg(test)]
        if super::crash::stopping("staged") {
            println!(
                "\nKeel staged work: {}",
                serde_json::to_string(&self.work).unwrap()
            );
        }
        boundary("staged");
        self.replace("CURRENT", next)?;
        self.work.switches += 1;
        self.work.index_retired += retire_pages;
        self.work.index_retired_bytes += retired_size;
        boundary("selected");
        if paired && journal.retired.is_empty() {
            boundary("retiring");
        }
        self.clean(&journal.retired)?;
        boundary("before-ack");
        Ok(())
    }

    pub fn recover(&mut self, domain: StoreId) -> Result<Head> {
        let head: Head = self.control("CURRENT")?;
        if head.domain != domain {
            return Err(Error::Corrupt("wrong authority"));
        }
        banks::check_layout(&head)?;
        // A process can die between rename and the directory sync.
        disk::remove(&self.layout.home.join("NEW"))?;
        self.sync_home()?;
        // Check the three selected roots and the current tip even when
        // they were not rewritten. Keep the journal on any refusal.
        super::catalog::Session::new(self, &head).check()?;
        if self.layout.home.join("PENDING").try_exists()? {
            let journal: Journal = self.control("PENDING")?;
            journal.check()?;
            if journal.domain != domain || journal.banks.is_some() != head.index.banked() {
                return Err(Error::Corrupt("foreign journal"));
            }
            let root = digest(&encode(&head)?);
            if journal.prior == root && journal.revision == add(head.revision, 1)? {
                if let Some(plan) = &journal.banks {
                    if plan.base != head.pairs {
                        return Err(Error::Corrupt("wrong predecessor watermark"));
                    }
                    plan.abandon(self)?;
                }
                self.clean(&journal.added)?;
                self.work.rolled_back_switches += 1;
            } else if journal.next == root && journal.revision == head.revision {
                for pin in &journal.added {
                    self.read(pin)?;
                }
                if let Some(plan) = &journal.banks {
                    plan.recover(self, &head)?;
                    self.work.index_retired += plan.reused();
                    self.work.index_retired_bytes += plan.retired_bytes;
                } else {
                    for p in journal.retired.iter().filter(|p| p.lane == Lane::Index) {
                        self.work.index_retired += 1;
                        self.work.index_retired_bytes += p.bytes;
                    }
                }
                self.clean(&journal.retired)?;
                self.work.recovered_switches += 1;
            } else {
                return Err(Error::Corrupt("ambiguous journal"));
            }
        }
        Ok(head)
    }
}
