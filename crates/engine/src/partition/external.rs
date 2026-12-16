use super::*;
use crate::{MAX_FRAME_BYTES, StoreOptions, audit, frame, require_health};
use std::path::Path;
mod backfill;
pub(crate) use backfill::Backfill;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(super) fn crash(point: u8) {
    tests::crash(point);
}

pub(crate) struct Transfer {
    tier: Tier,
    previous: Option<Prefix>,
    end: Prefix,
    bytes: Vec<u8>,
    staged: crate::tier::Staged,
    indexed_record: Option<Vec<u8>>,
    decision: placement::Decision,
}

pub(super) fn check_range(
    read: &ReadTransaction,
    raw: &[u8],
    dir: &Directory<'_>,
    prev: Prefix,
    routes: &Routes,
) -> Result<()> {
    let p = dir.prefix;
    if prev.through.checked_add(1) != Some(dir.first)
        || prev.partitions.checked_add(1) != Some(p.partitions)
        || p.bytes.checked_sub(prev.bytes) != Some(dir.span(p.through)?.end as u64)
    {
        return Err(Error::Corrupt("nonconsecutive tier range"));
    }
    verify_frames(read, raw, dir, routes)
}

pub(super) fn verify_frames(
    read: &ReadTransaction,
    raw: &[u8],
    dir: &Directory<'_>,
    routes: &Routes,
) -> Result<()> {
    let p = dir.prefix;
    let mut groups = Vec::new();
    let mut decoded = 0;
    for seq in dir.first..=p.through {
        let stored = &raw[dir.span(seq)?];
        check_codec(stored, Some(routes))?;
        decoded += frame::declared_size(stored)?;
        if decoded > MAX_FRAME_BYTES {
            return Err(Error::Corrupt("oversized tier range"));
        }
        let expanded = frame::resolve(stored, p.id, seq, |prior| Ok(&raw[dir.span(prior)?]))?;
        groups.push(frame::decode(
            expanded.as_deref().unwrap_or(stored),
            p.id,
            seq,
        )?);
    }
    audit::verify_groups(read, groups)?;
    Ok(())
}

impl Transfer {
    pub fn created(&self) -> bool {
        self.staged.created
    }
    pub fn rows(&self) -> u64 {
        self.end.through - self.previous.map_or(0, |p| p.through)
    }

    pub fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    pub fn indexed(&self) -> bool {
        self.indexed_record.is_some()
    }

    pub(crate) fn window_work(&self) -> WindowWork {
        self.decision.work
    }

    #[cfg(test)]
    pub fn prepare(reader: &Store) -> Result<Option<Self>> {
        Self::prepare_with(reader, Preview::default())
    }

    pub(crate) fn prepare_with(reader: &Store, preview: Preview) -> Result<Option<Self>> {
        let tier = reader
            .tier
            .as_ref()
            .ok_or(Error::Invalid("tier directory required"))?;
        if tier.extent_width() > 0 {
            return Err(Error::Invalid("coded extent transfer required"));
        }
        reader.observe(|| {
            let (previous, end, bytes, decision) = {
                let tx = reader.db.begin_read().storage()?;
                let Some(routes) = marker(&tx.open_table(METADATA).storage()?)? else {
                    return Ok(None);
                };
                let prev = routes
                    .external
                    .unwrap_or_else(|| Prefix::empty(routes.sealed.id));
                if prev.through == routes.sealed.through {
                    return Ok(None);
                }
                if tier.mode() == crate::TierReadMode::Frame && routes.indexed != routes.external {
                    return Err(Error::Invalid("existing tier proofs must catch up first"));
                }
                let info = schema::read_info(&tx)?;
                if prev.id != info.store_id || routes.sealed.through > info.head {
                    return Err(Error::Corrupt("wrong source for tier transfer"));
                }
                let packs = tx.open_table(PACKS).storage()?;
                let (key, raw) = packs
                    .range(prev.through + 1..)
                    .storage()?
                    .next()
                    .transpose()
                    .storage()?
                    .ok_or(Error::Corrupt("missing local range"))?;
                let dir = routes.directory(key.value(), raw.value())?;
                check_range(&tx, raw.value(), &dir, prev, &routes)?;
                (
                    routes.external,
                    dir.prefix,
                    raw.value().to_vec(),
                    routes.decide(tier, &packs, dir.prefix, raw.value().len(), preview)?,
                )
            };
            let staged = tier.stage(&bytes, decision.selection)?;
            let indexed_record = if tier.mode() == crate::TierReadMode::Frame {
                let dir = Directory::read(&bytes, end.through, end)?;
                Some(proof::build(staged.locator, &bytes, &dir)?)
            } else {
                None
            };
            #[cfg(test)]
            tests::crash(1);
            Ok(Some(Self {
                tier: tier.clone(),
                previous,
                end,
                bytes,
                staged,
                indexed_record,
                decision,
            }))
        })
    }

    pub fn install(self, writer: &mut Store) -> Result<()> {
        if !writer.tier.as_ref().is_some_and(|t| t.same(&self.tier)) {
            return Err(Error::Invalid("tier binding changed during transfer"));
        }
        writer.observe(|| {
            self.tier.confirm(&self.staged)?;
            let tx = writer.begin_write()?;
            {
                let mut meta = tx.open_table(METADATA).storage()?;
                let mut routes = marker(&meta)?.ok_or(Error::Corrupt("lost partition marker"))?;
                if routes.external != self.previous {
                    return Err(Error::Invalid("stale tier preparation"));
                }
                let mut packs = tx.open_table(PACKS).storage()?;
                if routes.sealed.id != self.end.id
                    || routes.sealed.through < self.end.through
                    || packs.len().storage()? != routes.sealed.partitions
                    || !packs
                        .get(self.end.through)
                        .storage()?
                        .is_some_and(|old| old.value() == self.bytes)
                {
                    return Err(Error::Corrupt("tier source changed"));
                }
                let original = self.staged.locator.encode();
                if self.indexed_record.is_some() {
                    if routes.indexed != self.previous {
                        return Err(Error::Invalid("tier proof coverage changed"));
                    }
                    routes.indexed = Some(self.end);
                }
                let record = self.indexed_record.as_deref().unwrap_or(&original);
                packs.insert(self.end.through, record).storage()?;
                routes.advance(&self.tier, self.staged.locator, self.end, &self.decision)?;
                meta.insert(LAYOUT_KEY, routes.encode().as_slice())
                    .storage()?;
            }
            require_health(&writer.poisoned)?;
            #[cfg(test)]
            tests::crash(2);
            tx.commit()
                .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
            #[cfg(test)]
            tests::crash(3);
            Ok(())
        })
    }
}

/// Materialize one external range at a time in a private backup copy, newest first.
pub(crate) fn hydrate(path: &Path, tier: &Tier, info: StoreInfo, max_bytes: u64) -> Result<()> {
    let db = crate::builder(StoreOptions {
        cache_bytes: 8 * 1024 * 1024,
    })?
    .open(path)
    .storage()?;
    if schema::inspect_bound(&db, Some(tier))? != info {
        return Err(Error::Corrupt("backup tier source changed"));
    }
    let mut cached = None;
    loop {
        let read = db.begin_read().storage()?;
        let mut routes = marker(&read.open_table(METADATA).storage()?)?
            .ok_or(Error::Corrupt("missing backup range marker"))?;
        let Some(last) = routes.external else { break };
        let packs = read.open_table(PACKS).storage()?;
        let locator = packs
            .get(last.through)
            .storage()?
            .ok_or(Error::Corrupt("missing backup locator"))?;
        let entry = proof::Entry::parse(&routes, last.through, locator.value())?;
        let loc = entry.loc;
        if let Some(span) = loc.extent
            && span.index + 1 == span.count
        {
            let unit = extent::Unit::read(&packs, &routes, span.after, span.count)?
                .ok_or(Error::Corrupt("incomplete backup extent"))?;
            if unit.records.last().map(|r| r.0) != Some(last.through) {
                return Err(Error::Corrupt("wrong backup extent boundary"));
            }
        }
        let bytes = match cached.take() {
            Some((prior, raw)) if prior == loc => raw,
            Some(_) => return Err(Error::Corrupt("backup tier locator changed")),
            None => tier.read(loc)?,
        };
        let dir = routes.directory(last.through, &bytes)?;
        entry.verify_full(&bytes, &dir)?;
        drop(locator);
        let previous = match packs
            .range(..last.through)
            .storage()?
            .next_back()
            .transpose()
            .storage()?
        {
            None => None,
            Some((key, record)) => {
                let prior_loc = proof::Entry::parse(&routes, key.value(), record.value())?.loc;
                if let (Some((_, before)), Some((_, after))) = (prior_loc.route, loc.route)
                    && before >> 4 > (after >> 4) + 1
                {
                    return Err(Error::Corrupt("coded horizon moved backwards"));
                }
                let prior = tier.read(prior_loc)?;
                let prefix = routes.directory(key.value(), &prior)?.prefix;
                cached = Some((prior_loc, prior));
                Some(prefix)
            }
        };
        check_range(
            &read,
            &bytes,
            &dir,
            previous.unwrap_or_else(|| Prefix::empty(info.store_id)),
            &routes,
        )?;
        routes.retreat(loc, previous, &packs)?;
        drop(packs);
        drop(read);
        if routes.indexed == Some(last) {
            routes.indexed = previous;
        }
        let tx = crate::begin_write(&db, info.recovery_mode)?;
        tx.open_table(PACKS)
            .storage()?
            .insert(last.through, bytes.as_slice())
            .storage()?;
        tx.open_table(METADATA)
            .storage()?
            .insert(LAYOUT_KEY, routes.encode().as_slice())
            .storage()?;
        tx.commit().storage()?;
        if path.metadata()?.len() > max_bytes {
            return Err(Error::Limit("portable backup exceeds cap"));
        }
    }
    if schema::inspect(&db)? != info {
        return Err(Error::Corrupt("materialized backup changed history"));
    }
    Ok(())
}
