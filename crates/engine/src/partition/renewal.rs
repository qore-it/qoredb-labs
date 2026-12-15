//! One range per verification step. The immutable locator is the only repair authority.
use super::*;
use crate::tier::Mirror;
use crate::{MirrorOptions, RepairStats, StoreOptions};
use std::path::Path;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub struct TierRepairReport {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub after: u64,
    pub through: u64,
    pub next: Option<u64>,
    #[serde(flatten)]
    pub work: RepairStats,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MirrorCursor {
    pub through: u64,
    pub ranges: u64,
    pub bytes: u64,
}

impl MirrorCursor {
    pub(super) fn advance(self, dir: &Directory<'_>, length: u64) -> Result<Self> {
        let p = dir.prefix;
        let bytes = p
            .bytes
            .checked_add(p.directory_bytes()?)
            .ok_or(Error::Corrupt("tier byte count overflow"))?;
        if self.through.checked_add(1) != Some(dir.first)
            || ((self.through == 0 || self.ranges > 0)
                && (self.ranges.checked_add(1) != Some(p.partitions)
                    || self.bytes.checked_add(length) != Some(bytes)))
        {
            return Err(Error::Corrupt("mirror range chain mismatch"));
        }
        Ok(Self {
            through: p.through,
            ranges: p.partitions,
            bytes,
        })
    }

    fn step(
        self,
        read: &ReadTransaction,
        primary: &Tier,
        mirror: &Mirror,
    ) -> Result<Option<(Self, RepairStats)>> {
        let info = schema::read_info(read)?;
        let routes = marker(&read.open_table(METADATA).storage()?)?
            .ok_or(Error::Corrupt("lost tier routes"))?;
        let external = routes
            .external
            .ok_or(Error::Corrupt("lost external prefix"))?;
        if external.id != info.store_id
            || self.through >= external.through
            || external.through > info.head
        {
            return Err(Error::Corrupt("invalid mirror progress"));
        }
        let packs = read.open_table(PACKS).storage()?;
        let (end, raw) = packs
            .range(self.through + 1..)
            .storage()?
            .next()
            .transpose()
            .storage()?
            .ok_or(Error::Corrupt("missing mirror route"))?;
        let key = end.value();
        let entry = proof::Entry::parse(&routes, key, raw.value())?;
        let len = entry.loc.len() as u64;
        if len > mirror.options.max_bytes.saturating_sub(self.bytes) {
            return Ok(None);
        }
        mirror
            .check(primary, entry.loc, |bytes| {
                let dir = routes.directory(key, bytes)?;
                let next = self.advance(&dir, len)?;
                entry.verify_full(bytes, &dir)?;
                external::verify_frames(read, bytes, &dir, routes.compact)?;
                Ok(next)
            })
            .map(Some)
    }
}

pub(super) fn check_after(read: &ReadTransaction, after: u64, through: u64) -> Result<()> {
    if after > through
        || (after != 0
            && read
                .open_table(PACKS)
                .storage()?
                .get(after)
                .storage()?
                .is_none())
    {
        return Err(Error::Invalid("after must be an external range endpoint"));
    }
    Ok(())
}

impl Store {
    pub(crate) fn mirror_step(
        &self,
        cursor: MirrorCursor,
    ) -> Result<Option<(MirrorCursor, RepairStats)>> {
        let primary = self.tier.as_ref().ok_or(Error::Invalid("missing tier"))?;
        let mirror = primary.mirror().ok_or(Error::Invalid("missing mirror"))?;
        self.observe(|| cursor.step(&self.db.begin_read().storage()?, primary, mirror))
    }

    /// Exclusive, bounded recovery. Unlike ordinary open the damaged endpoint may be the first range.
    pub fn repair_tier(
        root: impl AsRef<Path>,
        options: StoreOptions,
        tier_dir: &Path,
        mirror_dir: &Path,
        after: u64,
        ranges: usize,
    ) -> Result<TierRepairReport> {
        if !(1..=256).contains(&ranges) {
            return Err(Error::Invalid("tier repair requires 1..=256 ranges"));
        }
        let root = root.as_ref();
        let primary = Tier::open(tier_dir)?;
        primary.check_root(root)?;
        let db = crate::builder(options)?
            .open(crate::authority_path(root)?)
            .storage()?;
        let mirror = Mirror::bind(&primary, mirror_dir, MirrorOptions::default())?;
        let info = schema::inspect_for_repair(&db, &primary)?;
        let external = tier_info(&db)?;
        let read = db.begin_read().storage()?;
        check_after(&read, after, external.through)?;
        let mut cursor = MirrorCursor {
            through: after,
            ..Default::default()
        };
        let mut work = RepairStats::default();
        while cursor.through < external.through && work.checked_ranges < ranges as u64 {
            let (next, stats) = cursor
                .step(&read, &primary, &mirror)?
                .ok_or(Error::Corrupt("tier repair length overflow"))?;
            cursor = next;
            work.add(stats);
        }
        Ok(TierRepairReport {
            store_id: info.store_id,
            head: info.head,
            external_through: external.through,
            external_ranges: external.partitions,
            external_bytes: external.file_bytes,
            after,
            through: cursor.through,
            next: (cursor.through < external.through).then_some(cursor.through),
            work,
        })
    }
}
