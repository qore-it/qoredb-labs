//! A fixed-size commitment to changed pages, not a second catalog.
use super::super::IndexLayout;
use super::super::{
    Blob, add,
    journal::{MAX_FILES, MAX_STAGE},
    tree,
};
use super::{BANK, CAPACITY, Disk, Error, HEADER, Head, Lane, Result, digest};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::next) struct Plan {
    pub base: u64,
    pub pairs: u64,
    pub count: u32,
    pub bytes: u64,
    pub retired_bytes: u64,
    commitment: String,
}

impl Plan {
    pub fn reused(&self) -> u64 {
        u64::from(self.count) - (self.pairs - self.base)
    }

    pub fn validate(&self) -> Result<()> {
        if self.pairs > CAPACITY
            || self.pairs < self.base
            || self.count == 0
            || u64::from(self.count) > self.pairs
            || u64::from(self.count) < self.pairs - self.base
            || self.count as usize > MAX_FILES
            || self.bytes > MAX_STAGE
            || self.bytes < u64::from(self.count) * HEADER as u64
            || self.retired_bytes > self.reused() * BANK
            || self.commitment.len() != 64
        {
            return Err(Error::Corrupt("invalid index transition"));
        }
        Ok(())
    }

    pub fn prepare(
        old: &Head,
        next: &Head,
        writes: &[(Blob, Vec<u8>)],
        retired: &[Blob],
    ) -> Result<Self> {
        let mut prior = BTreeSet::new();
        let mut retired_bytes = 0;
        for p in retired.iter().filter(|p| p.lane == Lane::Index) {
            p.validate()?;
            retired_bytes = add(retired_bytes, p.bytes)?;
            if p.revision > old.revision || p.id / 2 >= old.pairs || !prior.insert(p.id) {
                return Err(Error::Corrupt("invalid index predecessor"));
            }
        }
        let mut input = BTreeMap::new();
        let mut allocated = old.pairs;
        let mut bytes = 0;
        for (p, raw) in writes.iter().filter(|(p, _)| p.lane == Lane::Index) {
            p.validate()?;
            if p.revision != next.revision
                || p.bytes > BANK
                || p.bytes != raw.len() as u64
                || digest(raw) != p.digest
                || input.insert(p.id, (p, raw)).is_some()
            {
                return Err(Error::Corrupt("bad staged index page"));
            }
            if p.id / 2 < old.pairs {
                if !prior.remove(&(p.id ^ 1)) {
                    return Err(Error::Corrupt("index bank is not the twin"));
                }
            } else {
                if p.id & 1 != 0 || p.id / 2 != allocated {
                    return Err(Error::Corrupt("noncontiguous pair"));
                }
                allocated += 1;
            }
            bytes = add(bytes, p.bytes)?;
        }
        if !prior.is_empty() || allocated != next.pairs || input.len() > MAX_FILES {
            return Err(Error::Corrupt("unpaired replacement"));
        }
        let plan = Self {
            base: old.pairs,
            pairs: next.pairs,
            count: input.len() as u32,
            bytes,
            retired_bytes,
            commitment: digest(&serde_json::to_vec(
                &input.values().map(|(p, _)| *p).collect::<Vec<_>>(),
            )?),
        };
        plan.validate()?;
        plan.verify(next, |pin| {
            let (reference, data) = input
                .get(&pin.id)
                .ok_or(Error::Corrupt("missing changed path"))?;
            if *reference != pin {
                return Err(Error::Corrupt("bad changed reference"));
            }
            Ok(data.to_vec())
        })?;
        Ok(plan)
    }

    pub fn recover(&self, disk: &mut Disk, head: &Head) -> Result<()> {
        self.verify(head, |p| super::read(disk, p, head.pairs))
    }

    fn verify(&self, head: &Head, mut load: impl FnMut(&Blob) -> Result<Vec<u8>>) -> Result<()> {
        if !head.index.banked() || head.pairs != self.pairs {
            return Err(Error::Corrupt("wrong selected extent count"));
        }
        let mut pages = BTreeMap::new();
        let mut bytes = 0;
        let mut visit = |pin: &Blob| {
            pin.validate()?;
            if pin.lane != Lane::Index
                || pin.bytes > BANK
                || pin.id / 2 >= head.pairs
                || pages.len() >= self.count as usize
                || pages.insert(pin.id / 2, pin.clone()).is_some()
            {
                return Err(Error::Corrupt("invalid changed page set"));
            }
            bytes = add(bytes, pin.bytes)?;
            if bytes > self.bytes {
                return Err(Error::Corrupt("changed page byte limit"));
            }
            let data = super::unframe(head.domain, pin, load(pin)?)?;
            if head.index == IndexLayout::Darn {
                super::darn::body(&data)
            } else {
                Ok(data)
            }
        };
        let mut untouched = BTreeSet::new();
        let mut retain = |p: &Blob| {
            p.validate()?;
            if p.bytes > BANK || p.id / 2 >= self.base || !untouched.insert(p.id / 2) {
                return Err(Error::Corrupt("invalid retained bank"));
            }
            Ok(())
        };
        for root in [&head.order, &head.requests, &head.state] {
            tree::changed(root, head.revision, &mut retain, &mut visit)?;
        }
        if pages.len() != self.count as usize
            || pages.keys().any(|p| untouched.contains(p))
            || bytes != self.bytes
            || digest(&serde_json::to_vec(&pages.values().collect::<Vec<_>>())?) != self.commitment
        {
            return Err(Error::Corrupt("incomplete changed page set"));
        }
        Ok(())
    }
}
