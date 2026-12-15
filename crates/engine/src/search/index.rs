use super::records::*;
use crate::error::StorageResult;
use crate::read::feed_snapshot;
use crate::schema::{self, HISTORY, METADATA};
use crate::{
    Cut, Error, MAX_FRAME_BYTES, PageLimits, Result, Store, StoreId, Transaction, Version,
    require_health,
};
use redb::{
    ReadOnlyTable, ReadTransaction, ReadableDatabase, ReadableTable, ReadableTableMetadata,
    WriteTransaction,
};
use serde::{Deserialize, Serialize};

mod online;
pub(crate) use online::TextBatch;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextProgress {
    pub through: u64,
    pub head: u64,
    pub complete: bool,
    pub versions: u64,
    pub postings: u64,
    pub buckets: u64,
}

impl State {
    fn progress(self, head: u64) -> TextProgress {
        TextProgress {
            through: self.through,
            head,
            complete: self.through == head,
            versions: self.versions,
            postings: self.postings,
            buckets: self.buckets,
        }
    }

    fn check(&self, versions: u64, postings: u64, buckets: u64, cuts: u64) -> Result<()> {
        if (versions, postings, buckets, cuts)
            != (self.versions, self.postings, self.buckets, self.through)
        {
            return Err(Error::Corrupt("incomplete text index coverage"));
        }
        Ok(())
    }

    pub(super) fn validate(&self, tx: &ReadTransaction) -> Result<()> {
        let info = schema::read_info(tx)?;
        if self.through > info.head
            || self.versions > info.events
            || (self.through == info.head && self.versions != info.events)
        {
            return Err(Error::Corrupt("text coverage disagrees with store"));
        }
        self.check(
            tx.open_table(DOCS).storage()?.len().storage()?,
            tx.open_table(POSTINGS).storage()?.len().storage()?,
            tx.open_table(BUCKETS).storage()?.len().storage()?,
            tx.open_table(TOTALS).storage()?.len().storage()?,
        )
    }
}

impl Store {
    /// Enable or resume indexing of committed text. The last covered prefix is
    /// durable after each batch. Once caught up, writes maintain it atomically.
    pub fn index_text(&mut self, limit: Option<u64>) -> Result<TextProgress> {
        self.build_text(limit, false)
    }

    /// Replace only the derived text tables. An interrupted rebuild can be
    /// resumed with `index_text`; uncovered queries use the authority scan.
    pub fn rebuild_text_index(&mut self, limit: Option<u64>) -> Result<TextProgress> {
        self.build_text(limit, true)
    }

    fn build_text(&mut self, limit: Option<u64>, rebuild: bool) -> Result<TextProgress> {
        if self.extents.is_some() {
            return Err(Error::Unsupported(
                "text indexing requires a one-file store",
            ));
        }
        if limit == Some(0) {
            return Err(Error::Invalid("index limit must be positive"));
        }
        self.observe(|| {
            let cut = self.pin(None)?;
            let previous = if rebuild {
                None
            } else {
                let read = self.db.begin_read().storage()?;
                let state = load(&read, cut.store_id)?;
                if let Some(prefix) = state {
                    prefix.validate(&read)?;
                }
                state
            };
            let mut state = previous.unwrap_or_default();
            let target = Cut {
                sequence: cut
                    .sequence
                    .min(state.through.saturating_add(limit.unwrap_or(u64::MAX))),
                ..cut
            };
            if previous.is_none() {
                let tx = self.begin_write()?;
                if rebuild {
                    tx.delete_table(DOCS).storage()?;
                    tx.delete_table(TOTALS).storage()?;
                    tx.delete_table(BUCKETS).storage()?;
                    tx.delete_table(POSTINGS).storage()?;
                }
                state.check(
                    tx.open_table(DOCS).storage()?.len().storage()?,
                    tx.open_table(POSTINGS).storage()?.len().storage()?,
                    tx.open_table(BUCKETS).storage()?.len().storage()?,
                    tx.open_table(TOTALS).storage()?.len().storage()?,
                )?;
                save(&tx, cut.store_id, state)?;
                self.commit_index(tx)?;
            }
            while state.through < target.sequence {
                let page = feed_snapshot(
                    &self.db.begin_read().storage()?,
                    None,
                    self.tier.as_ref(),
                    target,
                    state.through,
                    PageLimits {
                        rows: 16,
                        bytes: MAX_FRAME_BYTES,
                        examined: 16,
                    },
                )?;
                let tx = self.begin_write()?;
                for group in &page.items {
                    append(&tx, &mut state, group)?;
                }
                save(&tx, cut.store_id, state)?;
                self.commit_index(tx)?;
            }
            Ok(state.progress(cut.sequence))
        })
    }

    fn commit_index(&self, tx: WriteTransaction) -> Result<()> {
        require_health(&self.poisoned)?;
        tx.commit()
            .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
        require_health(&self.poisoned)
    }

    pub fn text_progress(&self) -> Result<Option<TextProgress>> {
        self.observe(|| {
            let tx = self.db.begin_read().storage()?;
            let info = schema::read_info(&tx)?;
            let Some(state) = load(&tx, info.store_id)? else {
                return Ok(None);
            };
            state.validate(&tx)?;
            Ok(Some(state.progress(info.head)))
        })
    }
}

pub(crate) fn on_commit(tx: &WriteTransaction, group: &Transaction) -> Result<()> {
    let Some(mut state) = read_state(&tx.open_table(METADATA).storage()?, group.store_id)? else {
        return Ok(());
    };
    // Never jump past an incomplete build, including writes by an older client.
    if state.through < group.sequence - 1 {
        return Ok(());
    }
    append(tx, &mut state, group)?;
    save(tx, group.store_id, state)
}

fn append(tx: &WriteTransaction, state: &mut State, group: &Transaction) -> Result<()> {
    append_analyzed(
        tx,
        state,
        group.store_id,
        group.sequence,
        group.events.iter().map(Update::from),
    )
}

struct Update {
    key: Key,
    predecessor: Option<Key>,
    doc: Document,
    terms: std::collections::BTreeSet<u32>,
}

impl From<&Version> for Update {
    fn from(v: &Version) -> Self {
        let (doc, terms) = analyze(v);
        Self {
            key: key(v.id),
            predecessor: v.predecessor.map(key),
            doc,
            terms,
        }
    }
}

fn append_analyzed(
    tx: &WriteTransaction,
    state: &mut State,
    id: StoreId,
    sequence: u64,
    events: impl IntoIterator<Item = Update>,
) -> Result<()> {
    if increment(state.through)? != sequence {
        return Err(Error::Corrupt("non-consecutive text index update"));
    }
    let mut docs = tx.open_table(DOCS).storage()?;
    let mut buckets = tx.open_table(BUCKETS).storage()?;
    let mut postings = tx.open_table(POSTINGS).storage()?;
    let mut totals = tx.open_table(TOTALS).storage()?;
    state.check(
        docs.len().storage()?,
        postings.len().storage()?,
        buckets.len().storage()?,
        totals.len().storage()?,
    )?;
    let mut stats = totals_at(&totals, id, state.through)?;
    for event in events {
        let prior = if let Some(k) = event.predecessor {
            let mut old = document(&docs, id, k)?;
            if old.next.replace(sequence).is_some() {
                return Err(Error::Corrupt("text predecessor already superseded"));
            }
            let bytes = encode(id, ("doc", k), &old)?;
            docs.insert(k, bytes.as_slice()).storage()?;
            Some(old)
        } else {
            None
        };
        stats.apply(prior, event.doc)?;
        let k = event.key;
        let bytes = encode(id, ("doc", k), &event.doc)?;
        if docs.insert(k, bytes.as_slice()).storage()?.is_some() {
            return Err(Error::Corrupt("duplicate indexed document"));
        }
        state.versions = increment(state.versions)?;
        for bucket in event.terms {
            let previous = buckets.get(bucket).storage()?.map(|entry| entry.value());
            let n = match previous {
                Some(entry) => increment(checked(id, ("bucket", bucket), entry)?)?,
                None => {
                    state.buckets = increment(state.buckets)?;
                    1
                }
            };
            let posting = (bucket, k.0, k.1);
            let entry = count(id, ("posting", posting), n)?;
            if postings.insert(posting, entry).storage()?.is_some() {
                return Err(Error::Corrupt("duplicate posting"));
            }
            buckets
                .insert(bucket, count(id, ("bucket", bucket), n)?)
                .storage()?;
            state.postings = increment(state.postings)?;
        }
    }
    let stats = encode(id, ("totals", sequence), &stats)?;
    if totals
        .insert(sequence, stats.as_slice())
        .storage()?
        .is_some()
    {
        return Err(Error::Corrupt("duplicate text statistics"));
    }
    state.through = sequence;
    Ok(())
}

pub(crate) fn verify_page(tx: &ReadTransaction, groups: &[Transaction]) -> Result<()> {
    let Some(first) = groups.first() else {
        return Ok(());
    };
    let id = first.store_id;
    let Some(state) = load(tx, id)? else {
        return Ok(());
    };
    state.validate(tx)?;
    if first.sequence > state.through {
        return Ok(());
    }
    let totals = tx.open_table(TOTALS).storage()?;
    let docs = tx.open_table(DOCS).storage()?;
    let directory = tx.open_table(BUCKETS).storage()?;
    let postings = tx.open_table(POSTINGS).storage()?;
    let mut stats = totals_at(&totals, id, first.sequence - 1)?;
    for group in groups.iter().take_while(|g| g.sequence <= state.through) {
        for event in &group.events {
            let (doc, buckets) = analyze(event);
            let k = key(event.id);
            let prior = event
                .predecessor
                .map(|v| document(&docs, id, key(v)))
                .transpose()?;
            let stored = document(&docs, id, k)?;
            if prior.is_some_and(|d| d.next != Some(group.sequence))
                || stored.tokens != doc.tokens
                || stored.first != doc.first
                || stored.next != successor(tx, event, state.through)?
            {
                return Err(Error::Corrupt(
                    "audit: text version disagrees with authority",
                ));
            }
            stats.apply(prior, doc)?;
            for b in buckets {
                check_posting(&directory, &postings, id, (b, k.0, k.1))?;
            }
        }
        if stats != totals_at(&totals, id, group.sequence)? {
            return Err(Error::Corrupt(
                "audit: text statistics disagree with authority",
            ));
        }
    }
    Ok(())
}

fn successor(tx: &ReadTransaction, event: &Version, through: u64) -> Result<Option<u64>> {
    use std::ops::Bound::{Excluded, Included};
    let entity = event.entity.as_str();
    let history = tx.open_table(HISTORY).storage()?;
    let mut range = history
        .range((
            Excluded((entity, event.id.transaction)),
            Included((entity, through)),
        ))
        .storage()?;
    Ok(range
        .next()
        .transpose()
        .storage()?
        .map(|(key, _)| key.value().1))
}

fn check_posting(
    buckets: &ReadOnlyTable<u32, Count>,
    postings: &ReadOnlyTable<Posting, Count>,
    id: StoreId,
    p: Posting,
) -> Result<()> {
    let entry = postings
        .get(p)
        .storage()?
        .ok_or(Error::Corrupt("audit: missing posting"))?;
    let total = buckets
        .get(p.0)
        .storage()?
        .ok_or(Error::Corrupt("audit: missing bucket"))?;
    if checked(id, ("posting", p), entry.value())? > checked(id, ("bucket", p.0), total.value())? {
        return Err(Error::Corrupt("audit: posting beyond coverage"));
    }
    Ok(())
}
