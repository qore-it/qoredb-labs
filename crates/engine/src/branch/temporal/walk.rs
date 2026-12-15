use super::cursor::{self, Position};
use super::events::{Seek, Work};
use super::{RangePage, RangeQuery, RangeSelector, Snapshot};
use crate::{Error, PageLimits, Result, Selector, VersionId, frame};

struct Candidate {
    position: Position,
    id: Option<VersionId>,
    effective: Option<i64>,
}

impl Candidate {
    fn key(key: String, id: Option<VersionId>) -> Self {
        Self {
            position: Position::Key(key),
            id,
            effective: None,
        }
    }
}

struct Walk<'a> {
    view: &'a Snapshot,
    query: &'a RangeQuery,
    indexed: bool,
    work: Work,
}

impl Walk<'_> {
    fn changes(&mut self, key: &str, after: Option<&Position>) -> Result<Option<Candidate>> {
        match self.query.selector {
            RangeSelector::All | RangeSelector::RecordedChanges { .. } => {
                let (lower, upper) =
                    if let RangeSelector::RecordedChanges { start, end } = self.query.selector {
                        (start - 1, (end - 1).min(self.view.cut.sequence))
                    } else {
                        (0, self.view.cut.sequence)
                    };
                let last = match after {
                    Some(Position::Recorded(_, seq)) => *seq,
                    _ => lower,
                };
                if last >= upper {
                    return Ok(None);
                }
                Ok(self
                    .view
                    .next_version(key, last)?
                    .filter(|id| id.transaction <= upper)
                    .map(|id| Candidate {
                        position: Position::Recorded(key.into(), id.transaction),
                        id: Some(id),
                        effective: None,
                    }))
            }
            RangeSelector::EventChanges { start, end } => {
                let after = match after {
                    Some(Position::Event(_, t, n)) => Some((*t, *n)),
                    _ => None,
                };
                let seek = Seek::Changes { start, end, after };
                Ok(self
                    .work
                    .event(self.view, key, seek, self.indexed)?
                    .map(|e| Candidate {
                        position: Position::Event(key.into(), e.time, e.id.transaction),
                        id: Some(e.id),
                        effective: Some(e.time),
                    }))
            }
            _ => Ok(None),
        }
    }

    fn next(&mut self, after: Option<&Position>) -> Result<Option<Candidate>> {
        if let Some(position @ (Position::Recorded(..) | Position::Event(..))) = after
            && let Some(change) = self.changes(position.key(), after)?
        {
            return Ok(Some(change));
        }
        let mut prev = after.map(|p| p.key().to_owned());
        while let Some(key) = self.view.next_key(self.query.lower(), prev.as_deref())? {
            if !self.query.includes(&key) {
                break;
            }
            let Some(latest) = self.view.latest(&key)? else {
                self.work.skip()?;
                prev = Some(key);
                continue;
            };
            let item = match self.query.selector {
                RangeSelector::One(Selector::Latest) => Candidate::key(key, Some(latest)),
                RangeSelector::One(Selector::Oldest) => {
                    let first = self
                        .view
                        .oldest(&key)?
                        .ok_or(Error::Corrupt("missing oldest version"))?;
                    Candidate::key(key, Some(first))
                }
                RangeSelector::One(Selector::EventTime(t)) => {
                    let event = self
                        .work
                        .event(self.view, &key, Seek::State(t), self.indexed)?;
                    Candidate {
                        position: Position::Key(key),
                        id: event.map(|e| e.id),
                        effective: event.map(|e| e.time),
                    }
                }
                RangeSelector::One(Selector::Exact(_)) => unreachable!("direct lookup"),
                _ => self
                    .changes(&key, None)?
                    .unwrap_or_else(|| Candidate::key(key, None)),
            };
            return Ok(Some(item));
        }
        Ok(None)
    }
}

pub(super) fn read(
    view: &Snapshot,
    query: &RangeQuery,
    mut resume: Option<Position>,
    limits: PageLimits,
    indexed: bool,
) -> Result<RangePage> {
    let mut page = RangePage {
        cut: view.cut.clone(),
        selector: query.selector.label(),
        kind: query.kind(),
        items: Vec::new(),
        next: None,
        examined: 0,
        decoded_bytes: 0,
        skipped: 0,
        verified_versions: 0,
    };
    if let RangeSelector::One(Selector::Exact(id)) = query.selector {
        if (1..=view.cut.sequence).contains(&id.transaction) {
            page.examined = 1;
            let group = view.load(id.transaction, &mut page.decoded_bytes)?.0;
            if let Some(v) = group.events.into_iter().nth(usize::from(id.ordinal))
                && query.includes(&v.entity)
                && query.matches(&v)
            {
                let row = view.label(v)?;
                if frame::canonical_size(&row)? > limits.bytes {
                    return Err(Error::Limit("first range result exceeds byte budget"));
                }
                page.items.push(row);
            }
        }
        return Ok(page);
    }
    let mut walk = Walk {
        view,
        query,
        indexed,
        work: Work::default(),
    };
    let mut remaining = limits.bytes;
    let mut progressed = false;
    loop {
        let row = match walk.next(resume.as_ref()) {
            Ok(Some(row)) => row,
            Ok(None) => {
                resume = None;
                break;
            }
            Err(Error::Limit(_)) if progressed => break,
            Err(e) => return Err(e),
        };
        if page.examined == limits.examined || page.items.len() == limits.rows {
            break;
        }
        page.examined += 1;
        if let Some(id) = row.id {
            let version = match walk.work.version(view, id, row.position.key()) {
                Ok(version) => version,
                Err(Error::Limit(_)) if progressed => break,
                Err(e) => return Err(e),
            };
            if row.effective.is_some() && row.effective != version.event_time {
                return Err(Error::Corrupt(
                    "effective-time range disagrees with authority",
                ));
            }
            if query.matches(version) {
                let item = view.label(version.clone())?;
                let size = frame::canonical_size(&item)?;
                if size > remaining {
                    if page.items.is_empty() {
                        return Err(Error::Limit("first range result exceeds byte budget"));
                    }
                    break;
                }
                remaining -= size;
                page.items.push(item);
            }
        }
        resume = Some(row.position);
        progressed = true;
    }
    page.next = resume
        .as_ref()
        .map(|p| cursor::encode(&view.cut, query, p))
        .transpose()?;
    page.decoded_bytes = walk.work.decoded;
    page.skipped = walk.work.skipped;
    page.verified_versions = walk.work.verified;
    Ok(page)
}
