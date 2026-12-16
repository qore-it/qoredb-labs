//! One physical publication, independent of how many rows the caller requested.
use super::*;
use crate::tier::Pool;

pub(in crate::partition) struct Unit {
    pub records: Vec<(u64, Vec<u8>)>,
    pub locs: Vec<Locator>,
}

impl Unit {
    pub fn read(packs: &Table, routes: &Routes, after: u64, limit: usize) -> Result<Option<Self>> {
        let end = routes
            .external
            .ok_or(Error::Corrupt("missing physical prefix"))?
            .through;
        if after >= end {
            return Err(Error::Corrupt("physical cursor past prefix"));
        }
        let mut rows = packs.range(after + 1..=end).storage()?;
        let mut unit = Self {
            records: Vec::new(),
            locs: Vec::new(),
        };
        let mut n = 1;
        while unit.locs.len() < n {
            let (key, value) = rows
                .next()
                .transpose()
                .storage()?
                .ok_or(Error::Corrupt("missing extent member"))?;
            let loc = proof::Entry::parse(routes, key.value(), value.value())?.loc;
            if unit.locs.is_empty()
                && let Some(span) = loc.extent
            {
                if span.index != 0 || span.after != after {
                    return Err(Error::Corrupt("split extent boundary"));
                }
                n = span.count;
                if n > limit {
                    return Ok(None);
                }
            }
            unit.records.push((key.value(), value.value().to_vec()));
            unit.locs.push(loc);
        }
        if routes.extent.is_some() {
            verify_layout(after, &unit.locs)?;
        }
        Ok(Some(unit))
    }

    pub fn validate(
        &self,
        index: usize,
        bytes: &[u8],
        read: &ReadTransaction,
        routes: &Routes,
        at: &mut MirrorCursor,
    ) -> Result<()> {
        let (key, record) = self
            .records
            .get(index)
            .ok_or(Error::Corrupt("unknown extent index"))?;
        let entry = proof::Entry::parse(routes, *key, record)?;
        let dir = routes.directory(*key, bytes)?;
        let next = at.advance(&dir, bytes.len() as u64)?;
        entry.verify_full(bytes, &dir)?;
        external::verify_frames(read, bytes, &dir, routes)?;
        *at = next;
        Ok(())
    }

    pub fn repair(
        &self,
        read: &ReadTransaction,
        routes: &Routes,
        pool: &Pool,
        bill: &mut CodeRepairReport,
        mut at: MirrorCursor,
        live: bool,
    ) -> Result<MirrorCursor> {
        if routes.extent.is_some() {
            let check = |i, body: &[u8]| self.validate(i, body, read, routes, &mut at);
            if live {
                pool.renew_extent(&self.locs, bill, true, check)?;
            } else {
                pool.repair_extent(&self.locs, bill, check)?;
            }
        } else {
            pool.scrub_shards(self.locs[0], bill, |body| {
                self.validate(0, body, read, routes, &mut at)
            })?;
        }
        if self.records.last().map(|r| r.0) != Some(at.through) {
            return Err(Error::Corrupt("incomplete physical unit"));
        }
        Ok(at)
    }
}
