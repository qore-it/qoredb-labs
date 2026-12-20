//! Term-local projection of a bounded prefix, never a replacement for voting.
use super::{
    record::{Body, Bound},
    *,
};
use std::{collections::BTreeMap, time::Instant};

mod fields;
pub use fields::Field;
mod wire;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Serving {
    View,
    Index,
    Fields,
    Native(native::Policy),
    Stream(native::Policy),
}

impl Serving {
    pub(in crate::quorum) fn policy(self) -> Option<native::Policy> {
        match self {
            Self::Native(p) | Self::Stream(p) => Some(p),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Stamp {
    pub member: u8,
    pub offered_at: u64,
    pub accepted_through: u64,
    pub applied_through: u64,
    pub body_bytes: u64,
    pub body_sha256: String,
    pub page_sha256: String,
    pub record_sha256: String,
    pub stage_ns: u64,
    pub bind_ns: u64,
    pub activate_ns: u64,
    pub points: u64,
    pub follows: u64,
    pub point_bytes: u64,
    pub follow_bytes: u64,
}

struct Offer {
    name: String,
    body: Body,
    stamp: Stamp,
    prepared: Option<native::Prepared>,
    fields: Option<Vec<Field>>,
}

struct Window {
    record: Bound,
    stamp: Stamp,
    search: Option<native::Metadata>,
    work: Option<Construction>,
    fields: Option<Vec<Field>>,
}

pub(in crate::quorum) struct Live {
    pub(in crate::quorum) mode: Serving,
    anchor: Anchor,
    offered: Option<Offer>,
    accepted: Option<Window>,
    selected: Vec<Window>,
    keys: BTreeMap<u8, (usize, usize)>,
    pub(in crate::quorum) queries: u64,
}

fn elapsed(start: Instant) -> Result<u64> {
    start
        .elapsed()
        .as_nanos()
        .try_into()
        .map_err(|_| Failure::Limit)
}

impl Live {
    pub(in crate::quorum) fn new(state: &Status, mode: Serving) -> Result<Self> {
        if state.config.design != Design::Complete
            || state.member > 1
            || state.accepted.is_some()
            || state.sealed()
            || state.head != Head::initial(state.config.domain)
        {
            return Err(Failure::Invalid);
        }
        Ok(Self {
            mode,
            anchor: Anchor {
                config: state.config,
                term: state.term,
                tip: state.head.clone(),
                last: String::new(),
                bytes: 0,
            },
            offered: None,
            accepted: None,
            selected: Vec::with_capacity(WINDOWS),
            keys: BTreeMap::new(),
            queries: 0,
        })
    }

    pub(in crate::quorum) fn retain(&mut self, state: &Status) -> bool {
        if state.config != self.anchor.config || state.head != self.anchor.tip || state.sealed() {
            return false;
        }
        if state.term != self.anchor.term {
            if state.head.slot != 0 || state.accepted.is_some() {
                return false;
            }
            self.anchor.term = state.term;
            self.offered = None;
            self.accepted = None;
        }
        true
    }

    pub(in crate::quorum) fn stage(
        &mut self,
        state: &Status,
        mode: CutMode,
        name: &str,
        inputs: &[tx::Input],
        addresses: &[String],
        verified: Option<&Verified>,
    ) -> Result<()> {
        let start = Instant::now();
        if mode != CutMode::InlineSeal
            || inputs.len() != WIDTH
            || self.selected.len() >= WINDOWS
            || self.accepted.is_some()
            || state.accepted.is_some()
            || !self.retain(state)
        {
            return Err(Failure::Invalid);
        }
        let mut prepared = match self.mode {
            Serving::Stream(p) => Some(native::Prepared::new(p)),
            _ => None,
        };
        let body = Body::prepare_with(
            state.config,
            &state.head,
            inputs,
            addresses,
            verified,
            prepared.as_mut(),
        )?;
        let fields = if self.mode == Serving::Fields {
            Some(fields::capture(verified.ok_or(Failure::Invalid)?, inputs)?)
        } else {
            None
        };
        let mut stamp = Stamp {
            member: state.member,
            offered_at: state.head.slot,
            body_sha256: body.digest.clone(),
            ..Stamp::default()
        };
        stamp.stage_ns = elapsed(start)?
            .checked_add(verified.map_or(0, |v| v.elapsed_ns))
            .ok_or(Failure::Limit)?;
        self.offered = Some(Offer {
            name: name.into(),
            body,
            prepared,
            fields,
            stamp,
        });
        Ok(())
    }

    pub(in crate::quorum) fn bind(
        &mut self,
        state: &Status,
        name: &str,
        batch: &Batch,
        tip: &Head,
    ) -> Result<()> {
        let start = Instant::now();
        let Offer {
            name: offered,
            body,
            mut stamp,
            prepared,
            mut fields,
        } = self.offered.take().ok_or(Failure::Stale)?;
        let vote = state.accepted.as_ref().ok_or(Failure::Stale)?;
        if offered != name
            || state.term != self.anchor.term
            || state.head != self.anchor.tip
            || vote.term != state.term
            || vote.next != *tip
            || vote.width() != MAX_TAIL
        {
            return Err(Failure::Stale);
        }
        let record = body.bind(&self.anchor, batch, tip)?;
        if let Some(table) = &mut fields {
            fields::select(table, &record)?;
        }
        if record
            .index
            .keys
            .iter()
            .any(|k| self.keys.contains_key(&k.0))
            || record.index.requests.iter().any(|r| {
                self.selected
                    .iter()
                    .any(|w| w.record.index.requests.iter().any(|old| old.0 == r.0))
            })
        {
            return Err(Failure::Invalid);
        }
        let (search, work) = if let Some(policy) = self.mode.policy() {
            require(prepared.is_some() == matches!(self.mode, Serving::Stream(_)))?;
            let previous = self
                .selected
                .last()
                .and_then(|w| w.work.as_ref())
                .map(|w| w.frame.as_slice());
            let (m, w) = native::construct(&record, state.member, policy, prepared, previous)?;
            (Some(m), Some(w))
        } else {
            (None, None)
        };
        stamp.accepted_through = tip.slot;
        stamp.page_sha256 = record.stamp.clone();
        stamp.body_bytes = record.index.body_bytes as u64;
        stamp.bind_ns = elapsed(start)?;
        self.accepted = Some(Window {
            record,
            stamp,
            search,
            work,
            fields,
        });
        Ok(())
    }

    pub(in crate::quorum) fn activate(
        &mut self,
        state: &Status,
        votes: [u8; 2],
        tip: &Head,
        receipts: &[Receipt],
    ) -> Result<()> {
        let start = Instant::now();
        let mut next = self.accepted.take().ok_or(Failure::Stale)?;
        let page = &next.record.index;
        if votes != [0, 1]
            || state.term != self.anchor.term
            || page.parent != self.anchor.tip
            || state.head != *tip
            || page.tip != *tip
            || state.accepted.is_some()
        {
            return Err(Failure::Stale);
        }
        require(
            receipts.len() == WIDTH
                && next.record.bytes.get(..PAGE) == Some(page.page()?.as_slice()),
        )?;
        if next.search.is_some() || next.fields.is_some() {
            require(hash(&next.record.bytes[PAGE..]) == page.body_sha256)?;
        }
        for (i, receipt) in receipts.iter().enumerate() {
            require(
                receipt.store_id == state.config.domain
                    && receipt.sequence == page.parent.slot + i as u64 + 1
                    && usize::from(receipt.events) == page.keys.iter().filter(|k| k.2 == i).count(),
            )?;
        }
        for (offset, key) in page.keys.iter().enumerate() {
            self.keys.insert(key.0, (self.selected.len(), offset));
        }
        next.record.advance(&mut self.anchor);
        next.stamp.applied_through = tip.slot;
        next.stamp.activate_ns = elapsed(start)?;
        self.selected.push(next);
        Ok(())
    }

    pub(in crate::quorum) fn covers(&self, state: &Status, actor: u32, v: &View) -> bool {
        self.mode != Serving::View
            && actor == 0
            && v.branch == 0
            && v.policy == 0
            && v.cut.domain == state.config.domain
            && state.config == self.anchor.config
            && state.term == self.anchor.term
            && !state.sealed()
            && state.head == self.anchor.tip
            && state.accepted.is_none()
            && self.accepted.is_none()
            && !self.selected.is_empty()
            && v.cut.through == state.head.slot
    }

    pub(in crate::quorum) fn point(
        &mut self,
        view: &View,
        key: u8,
        select: Select,
    ) -> Result<Point> {
        if self.mode == Serving::Fields {
            return self
                .field_point(view, key, select)?
                .point(view, key, select);
        }
        let mut fetched = 0;
        let mut document = None;
        if let Some(&(g, j)) = self.keys.get(&key) {
            let window = self.selected.get(g).ok_or(Failure::Corrupt)?;
            let &Key(found, time, i, ordinal) =
                window.record.index.keys.get(j).ok_or(Failure::Corrupt)?;
            require(key == found)?;
            if !matches!(select,Select::Effective(t) if time>t) {
                let (input, n) = window.record.input(i)?;
                let slot = window.record.index.parent.slot + i as u64 + 1;
                let doc = Reader::document(&input, slot, ordinal)?;
                require(doc.key == key && doc.time == time && slot <= view.cut.through)?;
                fetched = n;
                document = Some(doc);
            }
        }
        let s = &mut self.selected.last_mut().ok_or(Failure::Stale)?.stamp;
        s.points = s.points.saturating_add(1);
        s.point_bytes = s.point_bytes.saturating_add(fetched);
        Ok(Point {
            view: view.clone(),
            key,
            select,
            document,
        })
    }

    pub(in crate::quorum) fn rank(
        &mut self,
        view: &View,
        q: &Query,
        limit: usize,
    ) -> Result<Option<Page<Hit>>> {
        let parts = self
            .selected
            .iter()
            .map(|w| Ok((&w.record, w.search.as_ref().ok_or(Failure::Corrupt)?)))
            .collect::<Result<Vec<_>>>()?;
        let results = native::search(&parts, view.cut.through, q)?;
        if results.total > limit {
            return Ok(None);
        }
        self.queries = self.queries.saturating_add(1);
        Ok(Some(Page {
            view: view.clone(),
            query: Some(q.clone()),
            items: results.items,
            next: None,
        }))
    }

    pub(in crate::quorum) fn follow(
        &mut self,
        previous: &View,
        next: &View,
    ) -> Result<Page<Delivery>> {
        if self.mode == Serving::Fields {
            return self.field_follow(previous, next)?.page(next);
        }
        let w = self.selected.last_mut().ok_or(Failure::Stale)?;
        let page = &w.record.index;
        require(previous.cut.through == page.parent.slot && next.cut.through == page.tip.slot)?;
        let mut items = vec![];
        for (i, entry) in page.requests.iter().enumerate() {
            if entry.4 != Verdict::Committed {
                continue;
            }
            let (input, n) = w.record.input(i)?;
            let position = page.parent.slot + i as u64 + 1;
            let changes = (0..input.writes.len())
                .map(|j| Reader::document(&input, position, j as u16))
                .collect::<Result<_>>()?;
            w.stamp.follow_bytes = w.stamp.follow_bytes.saturating_add(n);
            items.push(Delivery {
                position,
                branch: 0,
                request: input.id,
                changes,
            });
        }
        w.stamp.follows = w.stamp.follows.saturating_add(1);
        Ok(Page {
            view: next.clone(),
            query: None,
            items,
            next: None,
        })
    }

    pub(in crate::quorum) fn audit(&self, image: &Image) -> Result<Vec<Stamp>> {
        require(self.anchor == image.anchor && self.selected.len() == image.records.len())?;
        self.selected
            .iter()
            .zip(&image.records)
            .map(|(w, raw)| {
                require(&w.record.bytes == raw)?;
                Ok(Stamp {
                    record_sha256: hash(raw),
                    ..w.stamp.clone()
                })
            })
            .collect()
    }

    pub(in crate::quorum) fn construction(&self, state: &Status) -> Result<Vec<Construction>> {
        if self.mode.policy().is_none()
            || self.anchor.tip != state.head
            || self.anchor.term != state.term
            || self.anchor.config != state.config
            || self.accepted.is_some()
            || self.selected.is_empty()
        {
            return Err(Failure::Stale);
        }
        self.selected
            .iter()
            .map(|w| {
                let work = w.work.as_ref().ok_or(Failure::Corrupt)?;
                require(
                    work.member == state.member
                        && work.through == w.stamp.applied_through
                        && work.frame.get(74..74 + w.record.bytes.len())
                            == Some(w.record.bytes.as_slice()),
                )?;
                Ok(work.clone())
            })
            .collect()
    }

    pub(in crate::quorum) fn terminal(&self, state: &Status) -> Result<Vec<u8>> {
        let policy = self.mode.policy().ok_or(Failure::Invalid)?;
        let frames = self.construction(state)?;
        let last = frames.last().ok_or(Failure::Stale)?;
        native::Archive::seal(state.member, policy, &self.anchor.tip, &last.frame)
    }
}
