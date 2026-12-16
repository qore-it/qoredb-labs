//! Digest-addressed triples or dual parity across four pairs of explicit storage slots.
use super::*;
use crate::StoreId;
mod code;
mod rebuild;
mod scrub;
pub(crate) use code::extent::ExtentStage;
pub use code::{CodeRepairOptions, TierCodeStatus};
pub use rebuild::{PoolMemberWork, PoolRepairOptions};

pub(crate) const SLOTS: usize = 8;
const REPLICAS: usize = 3;

impl Locator {
    pub(crate) fn slots(self) -> [usize; REPLICAS] {
        std::array::from_fn(|i| {
            let pair = (usize::from(self.digest[0]) + i) % 4;
            2 * pair + usize::from((self.digest[1] >> pair) & 1)
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TierPoolStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub enabled: bool,
    pub available_mask: u8,
    pub replicas: u8,
    pub read_attempts: u64,
    pub verified_reads: u64,
    pub missing: u64,
    pub corrupt: u64,
    pub failovers: u64,
    pub read_bytes: u64,
    pub rejected_bytes: u64,
    pub created: u64,
    pub reused: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
}

#[derive(Default, Clone, Copy)]
struct Counts {
    read_attempts: u64,
    verified_reads: u64,
    missing: u64,
    corrupt: u64,
    failovers: u64,
    read_bytes: u64,
    rejected_bytes: u64,
    created: u64,
    reused: u64,
    written_bytes: u64,
    readback_bytes: u64,
}

impl Store {
    pub fn tier_pool(&self) -> Result<TierPoolStatus> {
        let info = self.tier()?;
        let pool = self
            .tier
            .as_ref()
            .and_then(Tier::pool)
            .filter(|p| p.code.is_none());
        let c = pool.map(|p| *p.counts()).unwrap_or_default();
        Ok(TierPoolStatus {
            store_id: info.store_id,
            head: info.head,
            external_through: info.through,
            external_ranges: info.partitions,
            external_bytes: info.file_bytes,
            enabled: pool.is_some(),
            available_mask: self.observe(|| pool.map_or(Ok(0), Pool::available_mask))?,
            replicas: if pool.is_some() { REPLICAS as u8 } else { 0 },
            read_attempts: c.read_attempts,
            verified_reads: c.verified_reads,
            missing: c.missing,
            corrupt: c.corrupt,
            failovers: c.failovers,
            read_bytes: c.read_bytes,
            rejected_bytes: c.rejected_bytes,
            created: c.created,
            reused: c.reused,
            written_bytes: c.written_bytes,
            readback_bytes: c.readback_bytes,
        })
    }

    pub(crate) fn reset_pool_counters(&self) {
        if let Some(p) = self.tier.as_ref().and_then(Tier::pool) {
            *p.counts() = Counts::default();
            if let Some(code) = &p.code {
                *code.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
            }
        }
    }
}

pub(crate) struct Pool {
    code: Option<Mutex<code::Counters>>,
    slots: [Option<Tier>; SLOTS],
    mask: u8,
    counts: Mutex<Counts>,
}

impl Pool {
    pub(super) fn coded(&self) -> bool {
        self.code.is_some()
    }

    pub(super) fn open(parent: &Tier, root: &Path, coded: bool) -> Result<Self> {
        let mut slots = std::array::from_fn(|_| None);
        let mut mask = 0u8;
        let mut missing_pairs = 0u8;
        let directory = &parent.0.files;
        let origin = directory.dir.metadata()?;
        let mut ids = vec![(origin.dev(), origin.ino())];
        for (i, slot) in slots.iter_mut().enumerate() {
            let path = directory.path.join(format!("slot-{i}"));
            if fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                missing_pairs |= 1 << (i / 2);
                continue;
            }
            let member = Tier::open(&path)?;
            member.check_root(root)?;
            let meta = member.0.files.dir.metadata()?;
            let id = (meta.dev(), meta.ino());
            if ids.contains(&id) || member.0.files.path != path {
                return Err(Error::Invalid("tier pool directories must be distinct"));
            }
            ids.push(id);
            mask |= 1 << i;
            *slot = Some(member);
        }
        parent.check_binding()?;
        if missing_pairs.count_ones() > 2 {
            return Err(Error::Invalid(
                "tier pool missing members in more than two pairs",
            ));
        }
        Ok(Self {
            code: coded.then(Mutex::default),
            slots,
            mask,
            counts: Mutex::default(),
        })
    }

    pub(crate) fn complete(&self) -> bool {
        self.mask == u8::MAX
    }

    fn available_mask(&self) -> Result<u8> {
        let mut mask = 0;
        for (index, slot) in self.slots.iter().enumerate() {
            if let Some(tier) = slot
                && tier.available()?
            {
                mask |= 1 << index;
            }
        }
        Ok(mask)
    }

    fn member(&self, i: usize) -> Result<&Tier> {
        self.slots[i]
            .as_ref()
            .ok_or(Error::Invalid("tier pool member is unavailable"))
    }

    fn counts(&self) -> std::sync::MutexGuard<'_, Counts> {
        self.counts.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn stage(&self, loc: Locator, bytes: &[u8]) -> Result<Staged> {
        if !self.complete() {
            return Err(Error::Invalid("tier pool transfer requires all members"));
        }
        if self.code.is_some() {
            return self.stage_code(loc, bytes);
        }
        let mut ids = Vec::with_capacity(REPLICAS);
        let mut created = false;
        for i in loc.slots() {
            let (new, id) = self.member(i)?.stage_one(loc, bytes)?;
            if ids
                .iter()
                .any(|(_, seen): &(usize, Identity)| (id.0, id.1) == (seen.0, seen.1))
            {
                return Err(Error::Corrupt("pool replicas share a file"));
            }
            created |= new;
            ids.push((i, id));
            let mut c = self.counts();
            c.readback_bytes = c.readback_bytes.saturating_add(loc.len as u64);
            if new {
                c.created = c.created.saturating_add(1);
                c.written_bytes = c.written_bytes.saturating_add(loc.len as u64);
            } else {
                c.reused = c.reused.saturating_add(1);
            }
            #[cfg(test)]
            crash(ids.len());
        }
        Ok(Staged {
            locator: loc,
            created,
            verified: Witness::Pool(ids),
        })
    }

    pub(super) fn confirm(&self, loc: Locator, ids: &[(usize, Identity)]) -> Result<()> {
        if self.code.is_some() {
            return self.confirm_code(loc, ids);
        }
        for &(i, id) in ids {
            let member = self.member(i)?;
            member.check_binding()?;
            if identity(&member.required(loc)?)? != id {
                return Err(Error::Corrupt(
                    "staged pool member changed before publication",
                ));
            }
        }
        Ok(())
    }

    fn fetch(
        &self,
        loc: Locator,
        span: Range<usize>,
        expected: &[u8],
    ) -> Result<(Vec<u8>, usize, Identity)> {
        let mut missing = 0;
        let mut corrupt = 0;
        let mut rejected = 0;
        let name = loc.name();
        for i in loc.slots() {
            let Some(dir) = self.slots[i].as_ref() else {
                missing += 1;
                continue;
            };
            if !dir.available()? {
                missing += 1;
                continue;
            }
            let Some((file, meta)) = dir.regular(&name)? else {
                missing += 1;
                continue;
            };
            if meta.len() != loc.len as u64 {
                corrupt += 1;
                continue;
            }
            let mut bytes = vec![0; span.len()];
            file.read_exact_at(&mut bytes, span.start as u64)
                .storage()?;
            if Sha256::digest(&bytes).as_slice() != expected {
                rejected += bytes.len() as u64;
                corrupt += 1;
                continue;
            }
            let mut c = self.counts();
            c.read_attempts = c.read_attempts.saturating_add(missing + corrupt + 1);
            c.verified_reads = c.verified_reads.saturating_add(1);
            c.missing = c.missing.saturating_add(missing);
            c.corrupt = c.corrupt.saturating_add(corrupt);
            c.failovers = c.failovers.saturating_add(u64::from(missing + corrupt > 0));
            c.read_bytes = c.read_bytes.saturating_add(bytes.len() as u64 + rejected);
            c.rejected_bytes = c.rejected_bytes.saturating_add(rejected);
            return Ok((bytes, i, stamp(&meta)));
        }
        Err(Error::Corrupt(
            "no verified pool replica for the referenced range",
        ))
    }
}

pub(super) struct Fetched {
    pub bytes: Vec<u8>,
    pub sources: [Option<(usize, Identity)>; 2],
}

impl Tier {
    pub(crate) fn pool(&self) -> Option<&Pool> {
        self.0.pool.as_deref()
    }

    pub(super) fn fetch_pool(
        &self,
        loc: Locator,
        span: Range<usize>,
        digest: &[u8],
        proof: Option<super::ProofUse>,
    ) -> Result<Fetched> {
        self.check_binding()?;
        let pool = self.pool().expect("pool read");
        let value = if pool.code.is_some() {
            pool.fetch_code(loc, span, digest)?
        } else {
            let (bytes, slot, id) = pool.fetch(loc, span, digest)?;
            Fetched {
                bytes,
                sources: [Some((slot, id)), None],
            }
        };
        let n = value.bytes.len() as u64;
        let mut io = self.0.files.reads.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(proof) = proof {
            io.frame(proof, n);
        } else {
            io.whole_reads = io.whole_reads.saturating_add(1);
            io.whole_bytes = io.whole_bytes.saturating_add(n);
        }
        Ok(value)
    }
}

#[cfg(test)]
thread_local! {
    static ABORT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
pub(crate) fn arm(point: usize) {
    ABORT.set(point);
}
#[cfg(test)]
fn crash(point: usize) {
    if ABORT.get() == point {
        std::process::abort();
    }
}
