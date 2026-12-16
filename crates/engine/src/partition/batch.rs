use super::format::TARGET_BYTES;
use super::*;
use crate::{MAX_FRAME_BYTES, audit, frame, require_health};
use sha2::{Digest, Sha256};

struct Rewrite {
    originals: Vec<Vec<u8>>,
    digest: [u8; 32],
    converted: usize,
}

pub(crate) struct Batch {
    source: PartitionInfo,
    sealed: Prefix,
    bytes: Vec<u8>,
    rewrite: Option<Rewrite>,
    pub input_bytes: u64,
    pub packing: frame::PackWork,
    pub plan: frame::PlanWork,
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
        Self::prepare_with(store, rows, hot_rows, false)
    }

    pub fn converted(&self) -> usize {
        self.rewrite.as_ref().map_or(0, |r| r.converted)
    }

    pub fn prepare_with(
        store: &Store,
        rows: usize,
        hot_rows: u64,
        compact: bool,
    ) -> Result<Option<Self>> {
        Self::prepare_mode(store, rows, hot_rows, compact, frame::FramePacking::Off)
    }

    pub fn prepare_mode(
        store: &Store,
        rows: usize,
        hot_rows: u64,
        compact: bool,
        mode: frame::FramePacking,
    ) -> Result<Option<Self>> {
        Self::prepare_observed(store, rows, hot_rows, compact, mode, &[])
    }

    pub(crate) fn prepare_observed(
        store: &Store,
        rows: usize,
        hot_rows: u64,
        compact: bool,
        mode: frame::FramePacking,
        hits: &[u64],
    ) -> Result<Option<Self>> {
        if !compact && mode != frame::FramePacking::Off {
            return Err(Error::Invalid("packing requires compact sealing"));
        }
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
            let mut offsets: Vec<u32> = Vec::new();
            let mut groups = Vec::new();
            let mut decoded = 0;
            let mut originals = Vec::new();
            let mut converted = 0;
            let mut input = 0;
            let mut packing = frame::PackWork::default();
            for seq in source.through + 1..=source.through + rows as u64 {
                let frame = hot
                    .get(seq)
                    .storage()?
                    .ok_or(Error::Corrupt("missing partition source"))?;
                let raw = frame.value();
                check_codec(raw, None)?;
                let size = frame::declared_size(raw)?;
                if decoded + size > MAX_FRAME_BYTES
                    || (input > 0 && input + raw.len() > TARGET_BYTES)
                {
                    break;
                }
                let group = frame::decode(raw, source.store_id, seq)?;
                let candidate = if compact {
                    originals.push(raw.to_vec());
                    frame::compact_candidate(&group, raw)?
                } else {
                    None
                };
                let prior = group.events[0]
                    .predecessor
                    .and_then(|p| p.transaction.checked_sub(source.through + 1))
                    .map(|index| index as usize);
                let anchor = prior.filter(|&i| i < offsets.len()).map(|i| {
                    let start = if i == 0 { 0 } else { offsets[i - 1] as usize };
                    &bytes[start..offsets[i] as usize]
                });
                let packed = packing.select(
                    mode,
                    &group,
                    raw,
                    candidate.as_deref().unwrap_or(raw).len(),
                    anchor,
                )?;
                let candidate = packed.or(candidate);
                converted += usize::from(candidate.is_some());
                groups.push(group);
                decoded += size;
                input += raw.len();
                bytes.extend_from_slice(candidate.as_deref().unwrap_or(raw));
                offsets.push(bytes.len() as u32);
                if input >= TARGET_BYTES {
                    break;
                }
            }
            let plan = if mode.plans() {
                let recent = if mode == frame::FramePacking::Adaptive {
                    hits
                } else {
                    &[]
                };
                let work = packing.plan(
                    &groups,
                    &originals,
                    &mut bytes,
                    &mut offsets,
                    recent,
                    proof::record_bytes(groups.len()),
                )?;
                let mut from = 0;
                converted = 0;
                for (&end, original) in offsets.iter().zip(&originals) {
                    converted += usize::from(end as usize - from < original.len());
                    from = end as usize;
                }
                work
            } else {
                frame::PlanWork::default()
            };
            audit::verify_groups(&read, groups)?;
            let sealed = source.prefix().seal(&mut bytes, &offsets)?;
            let rewrite = (converted > 0).then(|| Rewrite {
                originals,
                converted,
                digest: Sha256::digest(&bytes).into(),
            });
            Ok(Some(Self {
                source,
                sealed,
                bytes,
                rewrite,
                input_bytes: input as u64,
                packing,
                plan,
                decoded,
            }))
        })
    }

    pub fn install(self, store: &mut Store) -> Result<()> {
        store.observe(|| {
            let mut info = store.info()?;
            if store.extents.is_some()
                || info.store_id != self.source.store_id
                || info.head < self.source.head
                || info.stored_frame_bytes < self.source.stored_frame_bytes
            {
                return Err(Error::Invalid("partition source changed"));
            }
            let directory = Directory::read(&self.bytes, self.sealed.through, self.sealed)?;
            if let Some(r) = &self.rewrite
                && Sha256::digest(&self.bytes).as_slice() != r.digest
            {
                return Err(Error::Corrupt("prepared compact range changed"));
            }
            let saved = self
                .input_bytes
                .checked_sub(self.moved_bytes())
                .ok_or(Error::Corrupt("partition expanded"))?;
            info.stored_frame_bytes = info
                .stored_frame_bytes
                .checked_sub(saved)
                .ok_or(Error::Corrupt("partition byte count underflow"))?;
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
                    let expected = match &self.rewrite {
                        Some(r) => r.originals[(seq - directory.first) as usize].as_slice(),
                        None => &self.bytes[directory.span(seq)?],
                    };
                    if original.value() != expected {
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
                    compact: self.rewrite.is_some() || routes.is_some_and(|r| r.compact),
                    packed: self.packing.temporal + self.packing.independent > 0
                        || routes.is_some_and(|r| r.packed),
                    sealed: self.sealed,
                    external: routes.and_then(|r| r.external),
                    indexed: routes.and_then(|r| r.indexed),
                    placement: routes.and_then(|r| r.placement),
                    extent: routes.and_then(|r| r.extent),
                };
                meta.insert(LAYOUT_KEY, updated.encode().as_slice())
                    .storage()?;
            }
            if saved > 0 {
                schema::write_info(&tx, info)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommitRequest, Mutation, Operation};

    #[test]
    fn verified_compact_candidate_cannot_change_before_install() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let mut db = Store::create(&path, Default::default()).unwrap();
        db.commit(&CommitRequest {
            request_id: "x".into(),
            mutations: vec![Mutation {
                entity: "item".into(),
                event_time: None,
                operation: Operation::Put {
                    payload: "alpha".into(),
                },
            }],
        })
        .unwrap();
        let before = db.info().unwrap();
        let mut candidate = Batch::prepare_with(&db, 1, 0, true).unwrap().unwrap();
        candidate.bytes[11] ^= 1;
        assert!(matches!(
            candidate.install(&mut db),
            Err(Error::Corrupt("prepared compact range changed"))
        ));
        drop(db);
        let db = Store::open(path, Default::default()).unwrap();
        assert_eq!(db.info().unwrap(), before);
        assert!(!db.compact_layout().unwrap());
    }
}
