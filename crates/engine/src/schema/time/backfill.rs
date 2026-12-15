//! Certify an existing event-time index in bounded, restartable batches.
use super::{Coverage, coverage};
use crate::error::StorageResult;
use crate::read::feed_snapshot;
use crate::schema::{HISTORY, METADATA, TIME, TIMED_KEY, read_info};
use crate::{Cut, Error, MAX_FRAME_BYTES, PageLimits, Result, Store, require_health};
use redb::ReadableDatabase;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeProgress {
    pub through: u64,
    pub head: u64,
    pub timed: u64,
    pub complete: bool,
}

impl Coverage {
    fn progress(&self, head: u64) -> TimeProgress {
        TimeProgress {
            through: self.through,
            head,
            timed: self.timed,
            complete: self.through == head,
        }
    }
}

impl Store {
    fn time_prefix(&self) -> Result<(Cut, Option<Coverage>, u64)> {
        if self.extents.is_some() {
            return Err(Error::Unsupported(
                "event-time verification requires a one-file store",
            ));
        }
        let read = self.db.begin_read().storage()?;
        let info = read_info(&read)?;
        let (marker, n) = coverage(&read, info)?;
        Ok((
            Cut {
                store_id: info.store_id,
                sequence: info.head,
            },
            marker,
            n,
        ))
    }

    /// The durable verified prefix, or `None` on an older store.
    pub fn time_progress(&self) -> Result<Option<TimeProgress>> {
        self.observe(|| {
            let (head, marker, _) = self.time_prefix()?;
            Ok(marker.map(|m| m.progress(head.sequence)))
        })
    }

    /// Check existing history and time rows against the transaction frames.
    /// Never synthesize missing rows or advance the business sequence.
    pub fn verify_time_index(&mut self, limit: Option<u64>) -> Result<TimeProgress> {
        if limit == Some(0) {
            return Err(Error::Invalid("index limit must be positive"));
        }
        self.observe(|| {
            let (head, previous, entries) = self.time_prefix()?;
            if let Some(marker) = &previous
                && marker.through == head.sequence
            {
                return Ok(marker.progress(head.sequence));
            }
            let mut marker = previous.unwrap_or_else(|| Coverage::new(head.store_id));
            let target = Cut {
                sequence: head
                    .sequence
                    .min(marker.through.saturating_add(limit.unwrap_or(u64::MAX))),
                ..head
            };
            loop {
                self.verify_time_batch(
                    &mut marker,
                    target,
                    PageLimits {
                        rows: 64,
                        bytes: MAX_FRAME_BYTES,
                        examined: 64,
                    },
                )?;
                marker.check(head.sequence, entries)?;
                self.save_time(&marker)?;
                if marker.through == target.sequence {
                    return Ok(marker.progress(head.sequence));
                }
            }
        })
    }

    fn save_time(&self, marker: &Coverage) -> Result<()> {
        let tx = self.begin_write()?;
        tx.open_table(METADATA)
            .storage()?
            .insert(TIMED_KEY, marker.encode()?.as_slice())
            .storage()?;
        require_health(&self.poisoned)?;
        tx.commit()
            .map_err(|e| Error::OutcomeUnknown(e.to_string()))
    }

    fn verify_time_batch(
        &self,
        marker: &mut Coverage,
        target: Cut,
        limits: PageLimits,
    ) -> Result<usize> {
        let tx = self.db.begin_read().storage()?;
        let page = feed_snapshot(
            &tx,
            None,
            self.tier.as_ref(),
            target,
            marker.through,
            limits,
        )?;
        if page.items.is_empty() && marker.through < target.sequence {
            return Err(Error::Corrupt("event-time verification made no progress"));
        }
        let history = tx.open_table(HISTORY).storage()?;
        let times = tx.open_table(TIME).storage()?;
        for group in &page.items {
            for event in &group.events {
                let key = event.entity.as_str();
                let ordinal = Some(event.id.ordinal);
                if history
                    .get((key, group.sequence))
                    .storage()?
                    .map(|r| r.value())
                    != ordinal
                {
                    return Err(Error::Corrupt("recorded history disagrees with frame"));
                }
                if let Some(t) = event.event_time
                    && times
                        .get((key, t, group.sequence))
                        .storage()?
                        .map(|r| r.value())
                        != ordinal
                {
                    return Err(Error::Corrupt("event-time index disagrees with frame"));
                }
            }
            marker.include(group)?;
        }
        Ok(page.decoded_bytes)
    }
}

pub(crate) struct TimeBatch {
    previous: Option<Coverage>,
    next: Coverage,
    pub decoded_bytes: usize,
}

impl TimeBatch {
    pub fn transactions(&self) -> usize {
        (self.next.through - self.previous.map_or(0, |p| p.through)) as usize
    }

    pub fn prepare(reader: &Store, limits: PageLimits) -> Result<Option<Self>> {
        reader.observe(|| {
            let (head, previous, entries) = reader.time_prefix()?;
            if previous.is_some_and(|p| p.through == head.sequence) {
                return Ok(None);
            }
            let mut next = previous.unwrap_or_else(|| Coverage::new(head.store_id));
            let decoded_bytes = reader.verify_time_batch(&mut next, head, limits)?;
            next.check(head.sequence, entries)?;
            Ok(Some(Self {
                previous,
                next,
                decoded_bytes,
            }))
        })
    }

    pub fn install(self, writer: &mut Store) -> Result<()> {
        writer.observe(|| {
            let (head, previous, entries) = writer.time_prefix()?;
            if head.store_id != self.next.id || head.sequence < self.next.through {
                return Err(Error::Corrupt("event-time backfill source changed"));
            }
            if previous != self.previous {
                return Err(Error::Invalid("concurrent event-time maintenance"));
            }
            self.next.check(head.sequence, entries)?;
            writer.save_time(&self.next)
        })
    }
}
