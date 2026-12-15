//! Analyze immutable frames without holding the publication lock.
use super::*;

pub(crate) struct TextBatch {
    source: Cut,
    previous: Option<State>,
    groups: Vec<(u64, Vec<Update>)>,
    pub decoded_bytes: usize,
}

impl TextBatch {
    pub fn transactions(&self) -> usize {
        self.groups.len()
    }

    pub fn prepare(reader: &Store, limits: PageLimits) -> Result<Option<Self>> {
        reader.observe(|| {
            let read = reader.db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            schema::time::check_history(&read, info)?;
            let source = Cut {
                store_id: info.store_id,
                sequence: info.head,
            };
            let previous = load(&read, info.store_id)?;
            if let Some(state) = previous {
                state.validate(&read)?;
                if state.through == info.head {
                    return Ok(None);
                }
            }
            let start = previous.unwrap_or_default().through;
            let page = feed_snapshot(&read, None, reader.tier.as_ref(), source, start, limits)?;
            if page.items.is_empty() && start < source.sequence {
                return Err(Error::Corrupt("no text backfill progress"));
            }
            let history = read.open_table(HISTORY).storage()?;
            for group in &page.items {
                for v in &group.events {
                    let row = history.get((v.entity.as_str(), group.sequence)).storage()?;
                    let previous = crate::read::history_endpoint(
                        &history,
                        &v.entity,
                        group.sequence - 1,
                        true,
                    )?;
                    if row.map(|o| o.value()) != Some(v.id.ordinal) || previous != v.predecessor {
                        return Err(Error::Corrupt(
                            "text source disagrees with recorded history",
                        ));
                    }
                }
            }
            drop(history);
            drop(read);
            let groups = page
                .items
                .into_iter()
                .map(|g| (g.sequence, g.events.iter().map(Update::from).collect()))
                .collect();
            Ok(Some(Self {
                source,
                previous,
                groups,
                decoded_bytes: page.decoded_bytes,
            }))
        })
    }

    pub fn install(self, writer: &mut Store) -> Result<()> {
        writer.observe(|| {
            let info = writer.info()?;
            if info.store_id != self.source.store_id || info.head < self.source.sequence {
                return Err(Error::Corrupt("text backfill source changed"));
            }
            let tx = writer.begin_write()?;
            let id = self.source.store_id;
            if read_state(&tx.open_table(METADATA).storage()?, id)? != self.previous {
                return Err(Error::Invalid("concurrent text maintenance"));
            }
            let mut state = self.previous.unwrap_or_default();
            if self.groups.is_empty() {
                // Install an empty manifest so the first write is indexed too.
                state.check(
                    tx.open_table(DOCS).storage()?.len().storage()?,
                    tx.open_table(POSTINGS).storage()?.len().storage()?,
                    tx.open_table(BUCKETS).storage()?.len().storage()?,
                    tx.open_table(TOTALS).storage()?.len().storage()?,
                )?;
            }
            for (sequence, events) in self.groups {
                append_analyzed(&tx, &mut state, id, sequence, events)?;
            }
            if state.versions > info.events
                || (state.through == info.head && state.versions != info.events)
            {
                return Err(Error::Corrupt("wrong text backfill coverage"));
            }
            save(&tx, id, state)?;
            writer.commit_index(tx)
        })
    }
}
