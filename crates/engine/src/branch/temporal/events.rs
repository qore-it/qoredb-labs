use crate::branch::Snapshot;
use crate::branch::catalog::{Layer, TIMES};
use crate::error::StorageResult;
use crate::schema::{HISTORY, TIME};
use crate::types::MAX_EXAMINED;
use crate::{Error, Result, Transaction, Version, VersionId};
use std::ops::Bound::{self, Excluded, Included};

type Coordinate = (i64, u64);
type Bounds = (Bound<Coordinate>, Bound<Coordinate>);

#[derive(Clone, Copy)]
pub(super) struct Event {
    pub time: i64,
    pub id: VersionId,
}

impl Event {
    fn position(self) -> Coordinate {
        (self.time, self.id.transaction)
    }
}

#[derive(Clone, Copy)]
pub(super) enum Seek {
    State(i64),
    Changes {
        start: i64,
        end: i64,
        after: Option<Coordinate>,
    },
}

impl Seek {
    fn bounds(self, through: u64) -> Bounds {
        match self {
            Self::State(bound) => (Included((i64::MIN, 0)), Included((bound, through))),
            Self::Changes { start, end, after } => (
                after.map_or(Included((start, 0)), Excluded),
                Excluded((end, 0)),
            ),
        }
    }

    fn prefer(self, candidate: Event, old: Event) -> bool {
        match self {
            Self::State(_) => candidate.position() > old.position(),
            Self::Changes { .. } => candidate.position() < old.position(),
        }
    }
}

#[derive(Default)]
pub(super) struct Work {
    pub decoded: usize,
    pub skipped: usize,
    pub verified: usize,
    legacy: Option<(String, Vec<Event>)>,
    frame: Option<Transaction>,
}

impl Work {
    // A sequence identifies one frame only inside this page's pinned lineage.
    pub fn version(&mut self, view: &Snapshot, id: VersionId, key: &str) -> Result<&Version> {
        if self
            .frame
            .as_ref()
            .is_none_or(|group| group.sequence != id.transaction)
        {
            self.frame = None;
            self.frame = Some(view.load(id.transaction, &mut self.decoded)?.0);
        }
        self.frame
            .as_ref()
            .and_then(|group| group.events.get(usize::from(id.ordinal)))
            .filter(|v| v.id == id && v.entity == key)
            .ok_or(Error::Corrupt("range index disagrees with transaction"))
    }

    pub fn skip(&mut self) -> Result<()> {
        if self.skipped == MAX_EXAMINED {
            return Err(Error::Limit("invisible range entry budget"));
        }
        self.skipped += 1;
        Ok(())
    }

    // Old stores with optional times have no independent count. Consult the
    // actual keyed versions rather than inferring absence from a sparse index.
    fn legacy(
        &mut self,
        view: &Snapshot,
        key: &str,
        through: u64,
        seek: Seek,
    ) -> Result<Option<Event>> {
        if self.legacy.as_ref().is_none_or(|(k, _)| k != key) {
            let history = view.read.open_table(HISTORY).storage()?;
            let times = view.read.open_table(TIME).storage()?;
            let mut list = Vec::new();
            for row in history.range((key, 1)..=(key, through)).storage()? {
                if self.verified == MAX_EXAMINED {
                    return Err(Error::Limit("legacy time verification budget"));
                }
                self.verified += 1;
                let (k, v) = row.storage()?;
                let id = VersionId {
                    transaction: k.value().1,
                    ordinal: v.value(),
                };
                if let Some(time) = self.version(view, id, key)?.event_time {
                    if times
                        .get((key, time, id.transaction))
                        .storage()?
                        .map(|row| row.value())
                        != Some(id.ordinal)
                    {
                        return Err(Error::Corrupt(
                            "legacy event-time index disagrees with authority",
                        ));
                    }
                    list.push(Event { time, id });
                }
            }
            list.sort_unstable_by_key(|v| v.position());
            self.legacy = Some((key.to_owned(), list));
        }
        let list = &self.legacy.as_ref().expect("loaded").1;
        Ok(match seek {
            Seek::State(bound) => list
                .partition_point(|e| e.time <= bound)
                .checked_sub(1)
                .map(|i| list[i]),
            Seek::Changes { start, end, after } => {
                let i = list.partition_point(|e| {
                    e.time < start || after.is_some_and(|a| e.position() <= a)
                });
                list.get(i).filter(|e| e.time < end).copied()
            }
        })
    }

    pub fn event(
        &mut self,
        view: &Snapshot,
        key: &str,
        seek: Seek,
        indexed: bool,
    ) -> Result<Option<Event>> {
        let mut selected = None;
        for layer in &view.layers {
            if layer.through <= layer.start {
                continue;
            }
            let candidate = if layer.serial == 0 && !indexed {
                self.legacy(view, key, layer.through, seek)?
            } else {
                self.indexed(view, layer, key, seek)?
            };
            if let Some(item) = candidate
                && selected.is_none_or(|old| seek.prefer(item, old))
            {
                selected = Some(item);
            }
        }
        Ok(selected)
    }

    fn indexed(
        &mut self,
        view: &Snapshot,
        layer: &Layer,
        key: &str,
        seek: Seek,
    ) -> Result<Option<Event>> {
        let (mut lo, mut hi) = seek.bounds(layer.through);
        let descending = matches!(seek, Seek::State(_));
        loop {
            let Some(item) = probe(view, layer, key, (lo, hi), descending)? else {
                return Ok(None);
            };
            if item.id.transaction <= layer.start {
                return Err(Error::Corrupt("effective index outside owning layer"));
            }
            if item.id.transaction <= layer.through {
                return Ok(Some(item));
            }
            self.skip()?;
            // Skip the whole invisible suffix at this timestamp, even on a tie.
            if descending {
                hi = Included((item.time, layer.through));
            } else {
                lo = Excluded((item.time, u64::MAX));
            }
        }
    }
}

fn probe(
    view: &Snapshot,
    layer: &Layer,
    key: &str,
    (lo, hi): Bounds,
    descending: bool,
) -> Result<Option<Event>> {
    let serial = layer.serial;
    if serial == 0 {
        let table = view.read.open_table(TIME).storage()?;
        let bound = |(t, n)| (key, t, n);
        let mut rows = table.range((lo.map(bound), hi.map(bound))).storage()?;
        let row = if descending {
            rows.next_back()
        } else {
            rows.next()
        };
        Ok(row.transpose().storage()?.map(|(k, v)| {
            let (_, time, transaction) = k.value();
            Event {
                time,
                id: VersionId {
                    transaction,
                    ordinal: v.value(),
                },
            }
        }))
    } else {
        let table = view.read.open_table(TIMES).storage()?;
        let bound = |(t, n)| (serial, key, t, n);
        let mut rows = table.range((lo.map(bound), hi.map(bound))).storage()?;
        let row = if descending {
            rows.next_back()
        } else {
            rows.next()
        };
        Ok(row.transpose().storage()?.map(|(k, v)| {
            let (_, _, time, transaction) = k.value();
            Event {
                time,
                id: VersionId {
                    transaction,
                    ordinal: v.value(),
                },
            }
        }))
    }
}
