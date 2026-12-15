use super::*;
use crate::tier::mirror::CopyState;

#[derive(Debug, Clone, Copy)]
pub struct PoolRepairOptions<'a> {
    pub after: u64,
    pub ranges: usize,
    pub member: Option<u8>,
    pub source_dir: Option<&'a Path>,
}

impl Default for PoolRepairOptions<'_> {
    fn default() -> Self {
        Self {
            after: 0,
            ranges: 32,
            member: None,
            source_dir: None,
        }
    }
}

impl PoolRepairOptions<'_> {
    pub fn validate(&self) -> Result<()> {
        if !(1..=256).contains(&self.ranges)
            || self.member.is_some_and(|slot| slot as usize >= SLOTS)
        {
            return Err(Error::Invalid(
                "pool repair requires 1..=256 ranges and member 0..=7",
            ));
        }
        if self.member.is_some() && self.source_dir.is_some() {
            return Err(Error::Invalid(
                "pool member and source are mutually exclusive",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PoolMemberWork {
    pub checked: u64,
    pub missing: u64,
    pub damaged: u64,
    pub created: u64,
    pub repaired: u64,
    pub read_bytes: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
}

impl Pool {
    pub(crate) fn prepare_repair(&self, parent: &Tier, source: Option<&Tier>) -> Result<()> {
        self.prepare_slots(parent, source, None)
    }

    pub(crate) fn prepare_slots(
        &self,
        parent: &Tier,
        source: Option<&Tier>,
        withhold: Option<u8>,
    ) -> Result<()> {
        let skipped = withhold.map_or(0u8, |g| 3 << (g * 2));
        if self.mask | skipped != u8::MAX {
            return Err(Error::Invalid("pool repair requires all eight directories"));
        }
        if let Some(source) = source {
            let path = &source.0.files.path;
            let root = &parent.0.files.path;
            if path.starts_with(root) || root.starts_with(path) {
                return Err(Error::Invalid(
                    "pool and source must be separate directories",
                ));
            }
            let src = source.0.files.dir.metadata()?;
            for other in self.slots.iter().flatten().chain(std::iter::once(parent)) {
                let meta = other.0.files.dir.metadata()?;
                if (src.dev(), src.ino()) == (meta.dev(), meta.ino()) {
                    return Err(Error::Invalid("pool source aliases a member"));
                }
            }
        }
        parent.check_binding()?;
        for (i, slot) in self.slots.iter().enumerate() {
            if skipped & (1 << i) != 0 {
                continue;
            }
            let member = slot.as_ref().expect("required repair slot");
            member.check_binding()?;
            member.sync_directory()?;
        }
        parent.sync_directory()
    }

    pub(crate) fn rebuild<T>(
        &self,
        loc: Locator,
        member: Option<u8>,
        source: Option<&Tier>,
        loads: Option<&[u64; SLOTS]>,
        costs: &mut [PoolMemberWork; SLOTS],
        validate: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        let mut order = loc.slots();
        if let Some(target) = member {
            order.sort_by_key(|&s| s != target as usize);
            if let Some(prior) = loads {
                let load = |i: usize| prior[i].saturating_add(costs[i].read_bytes);
                if load(order[2]) < load(order[1]) {
                    order.swap(1, 2);
                }
            }
        }
        let mut copies: Vec<(usize, CopyState)> = Vec::new();
        for i in order {
            let c = &mut costs[i];
            let observed = self.member(i)?.probe(loc, &mut c.read_bytes)?;
            c.checked += 1;
            let valid = observed.verified.is_some();
            if let Some(id) = observed.identity {
                if copies
                    .iter()
                    .any(|(_, p)| p.identity.is_some_and(|x| (x.0, x.1) == (id.0, id.1)))
                {
                    return Err(Error::Corrupt("pool replicas share a file"));
                }
                c.damaged += u64::from(!valid);
            } else {
                c.missing += 1;
            }
            copies.push((i, observed));
            if member.is_some() && valid {
                break;
            }
        }
        let name = loc.name();
        let seed = if let Some(src) = source {
            let mut read = 0;
            let file = src.probe(loc, &mut read)?;
            if file.verified.is_none() {
                return Err(Error::Corrupt("invalid or absent pool seed object"));
            }
            Some((src, file))
        } else {
            None
        };
        let donor = seed
            .as_ref()
            .map(|(_, f)| f)
            .or_else(|| copies.iter().map(|(_, p)| p).find(|p| p.verified.is_some()))
            .and_then(|p| p.verified.as_deref())
            .ok_or(Error::Corrupt("no verified donor for pool repair"))?;
        let verified = validate(donor)?;
        if let Some((src, file)) = &seed {
            src.unchanged(&name, file.identity)?;
        }
        for (i, p) in &copies {
            self.member(*i)?.unchanged(&name, p.identity)?;
        }
        for (i, p) in &copies {
            if p.verified.is_some() || member.is_some_and(|n| n as usize != *i) {
                continue;
            }
            let wrote = self.member(*i)?.restore_copy(loc, p.identity, donor)?;
            let c = &mut costs[*i];
            c.created += u64::from(p.identity.is_none());
            c.repaired += u64::from(p.identity.is_some());
            c.readback_bytes += loc.len as u64;
            if wrote {
                c.written_bytes += loc.len as u64;
            }
        }
        if let Some((src, file)) = &seed {
            src.unchanged(&name, file.identity)?;
        }
        for (i, p) in &copies {
            if p.verified.is_some() {
                self.member(*i)?.unchanged(&name, p.identity)?;
            }
        }
        Ok(verified)
    }
}
