use super::format::TARGET_BYTES;
use super::*;
use crate::{MAX_FRAME_BYTES, audit, frame, require_health};

pub(crate) struct Batch {
    source: PartitionInfo,
    sealed: Prefix,
    bytes: Vec<u8>,
    pub decoded: usize,
}

impl Batch {
    pub fn rows(&self) -> usize {
        (self.sealed.through - self.source.through) as usize
    }

    pub fn moved_bytes(&self) -> u64 {
        self.sealed.bytes - self.source.packed_frame_bytes
    }

    pub fn prepare(store: &Store, rows: usize, hot_rows: u64) -> Result<Option<Self>> {
        if store.extents.is_some() || !(1..=MAX_ROWS).contains(&rows) {
            return Err(Error::Invalid("invalid partition source or width"));
        }
        store.observe(|| {
            let read = store.db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            let source = coverage(&read, info, store.tier.as_ref(), false)?;
            if source.hot_rows.saturating_sub(hot_rows) < rows as u64 {
                return Ok(None);
            }
            let hot = read.open_table(FRAMES).storage()?;
            let mut bytes = Vec::new();
            let mut offsets = Vec::new();
            let mut groups = Vec::new();
            let mut decoded = 0;
            for seq in source.through + 1..=source.through + rows as u64 {
                let frame = hot
                    .get(seq)
                    .storage()?
                    .ok_or(Error::Corrupt("missing partition source"))?;
                let raw = frame.value();
                let size = frame::declared_size(raw)?;
                if decoded + size > MAX_FRAME_BYTES
                    || (!bytes.is_empty() && bytes.len() + raw.len() > TARGET_BYTES)
                {
                    break;
                }
                groups.push(frame::decode(raw, source.store_id, seq)?);
                decoded += size;
                bytes.extend_from_slice(raw);
                offsets.push(bytes.len() as u32);
                if bytes.len() >= TARGET_BYTES {
                    break;
                }
            }
            audit::verify_groups(&read, groups)?;
            let sealed = source.prefix().seal(&mut bytes, &offsets)?;
            Ok(Some(Self {
                source,
                sealed,
                bytes,
                decoded,
            }))
        })
    }

    pub fn install(self, store: &mut Store) -> Result<()> {
        store.observe(|| {
            let info = store.info()?;
            if store.extents.is_some()
                || info.store_id != self.source.store_id
                || info.head < self.source.head
                || info.stored_frame_bytes < self.source.stored_frame_bytes
            {
                return Err(Error::Invalid("partition source changed"));
            }
            let directory = Directory::read(&self.bytes, self.sealed.through, self.sealed)?;
            let tx = store.begin_write()?;
            {
                let mut meta = tx.open_table(METADATA).storage()?;
                let routes = marker(&meta)?;
                let previous = routes.map_or_else(|| Prefix::empty(info.store_id), |r| r.sealed);
                if previous != self.source.prefix() {
                    return Err(Error::Invalid("stale partition preparation"));
                }
                let mut packs = tx.open_table(PACKS).storage()?;
                let mut hot = tx.open_table(FRAMES).storage()?;
                if packs.len().storage()? != previous.partitions
                    || packs.last().storage()?.map(|r| r.0.value()).unwrap_or(0) != previous.through
                    || hot.len().storage()? != info.head - previous.through
                    || directory.first != previous.through + 1
                    || self.sealed.bytes > info.stored_frame_bytes
                    || (self.sealed.through == info.head)
                        != (self.sealed.bytes == info.stored_frame_bytes)
                {
                    return Err(Error::Corrupt("partition source coverage changed"));
                }
                for seq in directory.first..=self.sealed.through {
                    let original = hot
                        .remove(seq)
                        .storage()?
                        .ok_or(Error::Corrupt("partition source lost"))?;
                    if original.value() != &self.bytes[directory.span(seq)?] {
                        return Err(Error::Corrupt("partition source bytes changed"));
                    }
                }
                if packs
                    .insert(self.sealed.through, self.bytes.as_slice())
                    .storage()?
                    .is_some()
                {
                    return Err(Error::Corrupt("partition destination occupied"));
                }
                let updated = Routes {
                    sealed: self.sealed,
                    external: routes.and_then(|r| r.external),
                    indexed: routes.and_then(|r| r.indexed),
                };
                meta.insert(LAYOUT_KEY, updated.encode().as_slice())
                    .storage()?;
            }
            require_health(&store.poisoned)?;
            #[cfg(test)]
            super::tests::crash(false);
            tx.commit()
                .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
            #[cfg(test)]
            super::tests::crash(true);
            Ok(())
        })
    }
}

impl PartitionInfo {
    fn prefix(self) -> Prefix {
        Prefix {
            id: self.store_id,
            through: self.through,
            partitions: self.partitions,
            bytes: self.packed_frame_bytes,
        }
    }
}
