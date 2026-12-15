//! Certify an existing event-time index in bounded, restartable batches.
use super::{Coverage, coverage};
use crate::error::StorageResult;
use crate::read::feed_snapshot;
use crate::schema::{HISTORY, METADATA, TIME, TIMED_KEY, read_info};
use crate::{Cut, Error, MAX_FRAME_BYTES, PageLimits, Result, Store, require_health};
use redb::ReadableDatabase;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
                self.verify_time_batch(&mut marker, target)?;
                marker.check(head.sequence, entries)?;
                let tx = self.begin_write()?;
                tx.open_table(METADATA)
                    .storage()?
                    .insert(TIMED_KEY, marker.encode()?.as_slice())
                    .storage()?;
                require_health(&self.poisoned)?;
                tx.commit()
                    .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
                if marker.through == target.sequence {
                    return Ok(marker.progress(head.sequence));
                }
            }
        })
    }

    fn verify_time_batch(&self, marker: &mut Coverage, target: Cut) -> Result<()> {
        let tx = self.db.begin_read().storage()?;
        let limits = PageLimits {
            rows: 64,
            bytes: MAX_FRAME_BYTES,
            examined: 64,
        };
        let page = feed_snapshot(&tx, None, target, marker.through, limits)?;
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
        Ok(())
    }
}
