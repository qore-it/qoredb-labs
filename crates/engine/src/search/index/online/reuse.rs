//! One extra read of immutable, already committed frames. Test builds only.
use super::*;
use std::sync::{Arc, Weak};

mod tests;

const ROWS: usize = 16;

// Restores can share a StoreId and even the same head while containing
// different events. Nothing prepared here survives closing this backend.
pub(super) struct Binding {
    owner: Weak<redb::Database>,
    attempted: bool,
    widths: Vec<usize>,
    bytes: usize,
}

impl Binding {
    pub(super) fn check(&self, store: &Store, batch: &TextBatch) -> Result<()> {
        if !self.owner.ptr_eq(&Arc::downgrade(&store.db)) {
            return Err(Error::Invalid("different open text authority"));
        }
        let mut through = batch.snapshot().0;
        if batch.transactions() > ROWS || batch.decoded_bytes > MAX_FRAME_BYTES {
            return Err(Error::Limit("staged text batch exceeds budget"));
        }
        if batch.transactions() != self.widths.len() || batch.decoded_bytes != self.bytes {
            return Err(Error::Invalid("incomplete staged text batch"));
        }
        for ((sequence, updates), width) in batch.groups.iter().zip(&self.widths) {
            through = increment(through)?;
            if *sequence != through
                || through > batch.source.sequence
                || updates.is_empty()
                || updates.len() != *width
                || updates
                    .iter()
                    .enumerate()
                    .any(|(i, u)| u.key != (through, i as u16))
            {
                return Err(Error::Invalid("non-contiguous staged text input"));
            }
        }
        Ok(())
    }
}

impl TextBatch {
    pub(crate) fn reuse_prefix(reader: &Store) -> Result<Self> {
        if reader.extents.is_some() || reader.tier.is_some() {
            return Err(Error::Unsupported(
                "text reuse trial requires local authority",
            ));
        }
        let limits = PageLimits {
            rows: ROWS,
            examined: ROWS,
            bytes: MAX_FRAME_BYTES,
        };
        let mut batch =
            Self::prepare(reader, limits)?.ok_or(Error::Invalid("no missing text prefix"))?;
        batch.binding = Some(Binding {
            owner: Arc::downgrade(&reader.db),
            attempted: false,
            widths: batch.groups.iter().map(|g| g.1.len()).collect(),
            bytes: batch.decoded_bytes,
        });
        Ok(batch)
    }

    /// Retain only the proved prefix when a whole new transaction cannot fit.
    /// The returned snapshot head is not a coverage watermark.
    pub(crate) fn extend_once(&mut self, reader: &Store) -> Result<u64> {
        let binding = self
            .binding
            .as_ref()
            .ok_or(Error::Invalid("unbound text prefix"))?;
        binding.check(reader, self)?;
        if binding.attempted {
            return Err(Error::Invalid("text extension already attempted"));
        }
        self.binding.as_mut().unwrap().attempted = true;
        reader.observe(|| {
            let read = reader.db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            schema::time::check_history(&read, info)?;
            if info.store_id != self.source.store_id || info.head < self.source.sequence {
                return Err(Error::Corrupt("changed text authority"));
            }
            if load(&read, info.store_id)? != self.previous {
                return Err(Error::Invalid("concurrent text maintenance"));
            }
            if let Some(prior) = self.previous {
                prior.validate(&read)?;
            }
            let through = self.groups.last().map_or(self.snapshot().0, |g| g.0);
            let rows = ROWS - self.transactions();
            let bytes = MAX_FRAME_BYTES - self.decoded_bytes;
            if through != self.source.sequence || through == info.head || rows == 0 || bytes == 0 {
                return Ok(info.head);
            }
            let limits = PageLimits {
                rows,
                examined: rows,
                bytes,
            };
            let source = Cut {
                store_id: info.store_id,
                sequence: info.head,
            };
            let page = match checked_page(reader, &read, source, through, limits) {
                Err(Error::Limit("first result exceeds page byte budget")) => return Ok(info.head),
                other => other?,
            };
            drop(read);
            let binding = self.binding.as_mut().expect("bound prefix");
            binding
                .widths
                .extend(page.items.iter().map(|g| g.events.len()));
            binding.bytes += page.decoded_bytes;
            self.groups.extend(
                page.items
                    .into_iter()
                    .map(|g| (g.sequence, g.events.iter().map(Update::from).collect())),
            );
            self.decoded_bytes += page.decoded_bytes;
            self.source = source;
            Ok(info.head)
        })
    }

    pub(crate) fn staged_size(&self) -> (usize, usize) {
        self.groups
            .iter()
            .flat_map(|g| &g.1)
            .fold((0, 0), |(events, terms), u| {
                (events + 1, terms + u.terms.len())
            })
    }
}
