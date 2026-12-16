//! Pin immutable routing, not a database transaction. Advance only after verified repair.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Default)]
pub(crate) struct ScrubCursor {
    routes: Option<Routes>,
    pub at: MirrorCursor,
    pub fingerprint: [u8; 32],
}

pub(crate) struct ScrubStep {
    pub cursor: ScrubCursor,
    pub bill: CodeRepairReport,
    pub route_bytes: u64,
    pub record_bytes: u64,
}

impl ScrubCursor {
    fn step(
        self,
        read: &ReadTransaction,
        tier: &Tier,
        held: Option<u8>,
        returning: bool,
    ) -> Result<ScrubStep> {
        let info = schema::read_info(read)?;
        let load = || {
            marker(&read.open_table(METADATA).storage()?)?
                .ok_or(Error::Corrupt("lost scrub routes"))
        };
        let mut route_bytes = 0;
        let routes = match self.routes {
            Some(r) => r,
            None => {
                let r = load()?;
                route_bytes += r.encode().len() as u64;
                r
            }
        };
        let target = routes
            .external
            .ok_or(Error::Corrupt("missing scrub prefix"))?;
        if target.id != info.store_id
            || target.through > info.head
            || self.at.through >= target.through
        {
            return Err(Error::Corrupt("invalid code scrub cursor"));
        }
        let external = routes::coverage_info(info, Some(routes))?;
        let (group, withhold) = if returning {
            (held, None)
        } else {
            (None, held)
        };
        let mut bill = CodeRepairReport::empty(external, self.at.through, group, withhold);
        let packs = read.open_table(PACKS).storage()?;
        let (key, raw) = packs
            .range(self.at.through + 1..=target.through)
            .storage()?
            .next()
            .transpose()
            .storage()?
            .ok_or(Error::Corrupt("missing scrub range"))?;
        let key = key.value();
        let entry = proof::Entry::parse(&routes, key, raw.value())?;
        tier.check_binding()?;
        let pool = tier
            .pool()
            .filter(|_| tier.coded())
            .ok_or(Error::Invalid("code scrub requires --tier-code"))?;
        let at = pool.scrub_shards(entry.loc, &mut bill, |bytes| {
            let dir = routes.directory(key, bytes)?;
            let next = self.at.advance(&dir, bytes.len() as u64)?;
            entry.verify_full(bytes, &dir)?;
            external::verify_frames(read, bytes, &dir, &routes)?;
            Ok(next)
        })?;
        tier.check_binding()?;
        if key == target.through {
            pool.check_scrub_members()?;
            let last = load()?;
            route_bytes += last.encode().len() as u64;
            let end = last.external.ok_or(Error::Corrupt("lost scrub target"))?;
            if at.ranges != target.partitions
                || at.bytes != external.file_bytes
                || end.id != target.id
                || end.through < target.through
                || end.partitions < target.partitions
                || end.bytes < target.bytes
                || (end.through == target.through
                    && (end != target || last.placement != routes.placement))
            {
                return Err(Error::Corrupt("scrub coverage changed"));
            }
        }
        bill.through = key;
        bill.scanned_ranges = 1;
        let mut hash = Sha256::new();
        hash.update(self.fingerprint);
        hash.update(info.store_id.0);
        hash.update(key.to_be_bytes());
        hash.update(entry.loc.encode());
        let cursor = Self {
            routes: Some(routes),
            at,
            fingerprint: hash.finalize().into(),
        };
        Ok(ScrubStep {
            cursor,
            bill,
            route_bytes,
            record_bytes: raw.value().len() as u64,
        })
    }
}

impl Store {
    pub(crate) fn scrub_step(
        &self,
        cursor: ScrubCursor,
        held: Option<u8>,
        returned: Option<&Tier>,
    ) -> Result<ScrubStep> {
        let tier = returned
            .or(self.tier.as_ref())
            .ok_or(Error::Invalid("missing coded tier"))?;
        self.observe(|| {
            cursor.step(
                &self.db.begin_read().storage()?,
                tier,
                held,
                returned.is_some(),
            )
        })
    }
}
