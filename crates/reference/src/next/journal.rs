//! CURRENT is the only commit point. PENDING names exactly the files that
//! can be discarded on either side of the directory-synced switch.
use super::disk::{self, digest};
use super::{Blob, Disk, Error, Head, Result, SCHEMA, StoreId, add};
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
        if self.added.is_empty()
            || self.added.len() + self.retired.len() > MAX_FILES
            || self.prior == self.next
        {
            return Err(Error::Corrupt("invalid journal size or roots"));
        }
        let mut paths = BTreeSet::new();
        let mut total = 0;
        for (pins, staging) in [(&self.added, true), (&self.retired, false)] {
            for pin in pins {
                pin.validate()?;
                if pin.revision > self.revision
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

fn boundary(name: &str) {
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
        self.work.control_write_bytes += raw.len() as u64;
        if disk::read_file(&temp, CONTROL)? != raw {
            return Err(Error::Corrupt("control readback"));
        }
        self.work.readback_bytes += raw.len() as u64;
        fs::rename(&temp, self.layout.home.join(name))?;
        if name == "CURRENT" {
            boundary("renamed");
        }
        disk::sync(&self.layout.home)
    }

    pub fn initialize(&mut self, head: &Head) -> Result<()> {
        self.replace("CURRENT", head)
    }

    fn clean(&mut self, files: &[Blob]) -> Result<()> {
        let mut lanes = BTreeSet::new();
        for pin in files {
            if disk::remove(&pin.path(&self.layout))? {
                self.work.retired_files += 1;
                self.work.retired_bytes += pin.bytes;
                boundary("retiring");
            }
            lanes.insert(pin.lane);
        }
        for lane in lanes {
            disk::sync(&self.layout.lane(lane))?;
        }
        disk::remove(&self.layout.home.join("PENDING"))?;
        disk::sync(&self.layout.home)
    }

    pub fn publish(
        &mut self,
        old: &Head,
        next: &Head,
        writes: &[(Blob, Vec<u8>)],
        retired: Vec<Blob>,
    ) -> Result<()> {
        let journal = Journal {
            domain: old.domain,
            revision: next.revision,
            prior: digest(&encode(old)?),
            next: digest(&encode(next)?),
            added: writes.iter().map(|(p, _)| p.clone()).collect(),
            retired,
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
        self.replace("PENDING", &journal)?;
        boundary("planned");
        let mut lanes = BTreeSet::new();
        for (pin, raw) in writes {
            self.write(pin, raw)?;
            lanes.insert(pin.lane);
            boundary("partial");
        }
        for lane in lanes {
            disk::sync(&self.layout.lane(lane))?;
        }
        boundary("staged");
        self.replace("CURRENT", next)?;
        self.work.switches += 1;
        boundary("selected");
        self.clean(&journal.retired)?;
        boundary("before-ack");
        Ok(())
    }

    pub fn recover(&mut self, domain: StoreId) -> Result<Head> {
        let head: Head = self.control("CURRENT")?;
        if head.domain != domain || head.schema != SCHEMA {
            return Err(Error::Corrupt("wrong authority"));
        }
        // A process can die between rename and the directory sync.
        disk::remove(&self.layout.home.join("NEW"))?;
        disk::sync(&self.layout.home)?;
        if self.layout.home.join("PENDING").try_exists()? {
            let journal: Journal = self.control("PENDING")?;
            journal.check()?;
            if journal.domain != domain {
                return Err(Error::Corrupt("foreign journal"));
            }
            let root = digest(&encode(&head)?);
            if journal.prior == root && journal.revision == add(head.revision, 1)? {
                self.clean(&journal.added)?;
                self.work.rolled_back_switches += 1;
            } else if journal.next == root && journal.revision == head.revision {
                for pin in &journal.added {
                    self.read(pin)?;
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
