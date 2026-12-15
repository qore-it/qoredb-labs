use super::*;
use crate::tier::Staged;

pub(crate) struct Backfill {
    tier: Tier,
    staged: Staged,
    previous: Option<Prefix>,
    end: Prefix,
    record: Vec<u8>,
}

impl Backfill {
    pub fn rows(&self) -> u64 {
        self.end.through - self.previous.map_or(0, |p| p.through)
    }
    pub fn bytes(&self) -> u64 {
        self.staged.locator.len() as u64
    }

    pub fn prepare(reader: &Store) -> Result<Option<Self>> {
        let tier = reader
            .tier
            .as_ref()
            .ok_or(Error::Invalid("tier directory required"))?;
        reader.observe(|| {
            let (routes, key, locator) = {
                let read = reader.db.begin_read().storage()?;
                let Some(routes) = marker(&read.open_table(METADATA).storage()?)? else {
                    return Ok(None);
                };
                if routes.indexed == routes.external {
                    return Ok(None);
                }
                let through = routes.indexed.map_or(0, |p| p.through);
                let packs = read.open_table(PACKS).storage()?;
                let (k, row) = packs
                    .range(through + 1..)
                    .storage()?
                    .next()
                    .transpose()
                    .storage()?
                    .ok_or(Error::Corrupt("missing proof backfill source"))?;
                let loc = proof::Entry::parse(&routes, k.value(), row.value())?.loc;
                (routes, k.value(), loc)
            };
            let (bytes, staged) = tier.existing(locator)?;
            let dir = routes.directory(key, &bytes)?;
            let read = reader.db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            if dir.prefix.id != info.store_id || dir.prefix.through > info.head {
                return Err(Error::Corrupt("wrong tier proof source"));
            }
            let prev = routes
                .indexed
                .unwrap_or_else(|| Prefix::empty(info.store_id));
            check_range(&read, &bytes, &dir, prev, routes.compact)?;
            drop(read);
            let record = proof::build(locator, &bytes, &dir)?;
            Ok(Some(Self {
                tier: tier.clone(),
                staged,
                previous: routes.indexed,
                end: dir.prefix,
                record,
            }))
        })
    }

    pub fn install(self, writer: &mut Store) -> Result<()> {
        if !writer.tier.as_ref().is_some_and(|t| t.same(&self.tier)) {
            return Err(Error::Invalid("frame index source changed"));
        }
        writer.observe(|| {
            self.tier.confirm(&self.staged)?;
            let tx = writer.begin_write()?;
            {
                let mut meta = tx.open_table(METADATA).storage()?;
                let mut routes = marker(&meta)?.ok_or(Error::Corrupt("lost frame index source"))?;
                if routes.indexed != self.previous {
                    return Err(Error::Invalid("stale frame index preparation"));
                }
                let mut packs = tx.open_table(PACKS).storage()?;
                if routes
                    .external
                    .is_none_or(|p| p.id != self.end.id || p.through < self.end.through)
                    || !packs
                        .get(self.end.through)
                        .storage()?
                        .is_some_and(|v| v.value() == self.staged.locator.encode())
                {
                    return Err(Error::Corrupt(
                        "tier locator changed before proof installation",
                    ));
                }
                packs
                    .insert(self.end.through, self.record.as_slice())
                    .storage()?;
                routes.indexed = Some(self.end);
                meta.insert(LAYOUT_KEY, routes.encode().as_slice())
                    .storage()?;
            }
            require_health(&writer.poisoned)?;
            #[cfg(test)]
            super::tests::crash(4);
            tx.commit()
                .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
            #[cfg(test)]
            super::tests::crash(5);
            Ok(())
        })
    }
}
