//! Serial validation in submission order. Earlier accepted writes in the
//! same group participate in later guards, including range phantoms.
use super::{
    Decision, Encoding, Engine, Error, MAX_DEPTH, MAX_GROUP, MAX_PACK, Pin, Placement, Result,
    Submission, add,
    catalog::{self, Branch, Changes, EventRef, Index, Session},
    disk,
    guard::{self, Predecessor, View},
    id,
};
use qoredb::{Cut, TransactionRequest, Version};
use std::collections::BTreeMap;

struct Snapshot<'a, 'd> {
    session: &'a mut Session<'d>,
    chain: Vec<Pin>,
    prior: &'a [Decision],
    budget: usize,
}

impl Snapshot<'_, '_> {
    fn overlay(&self) -> impl Iterator<Item = &Version> {
        self.prior
            .iter()
            .rev()
            .filter(|d| d.branch == self.chain[0].branch)
            .flat_map(|d| &d.events)
    }

    fn evidence(&mut self, entity: &str) -> Result<Option<(Predecessor, usize)>> {
        fn full(v: &Version) -> Result<(Predecessor, usize)> {
            Ok((Predecessor::from(v), serde_json::to_vec(v)?.len()))
        }
        if let Some(v) = self.overlay().find(|v| v.entity == entity) {
            return full(v).map(Some);
        }
        let Some(found) = self.session.locate(&self.chain, entity)? else {
            return Ok(None);
        };
        #[cfg(test)]
        if let Some(value) = super::clasp::covered(self.session, &found)? {
            return Ok(Some(value));
        }
        full(&self.session.materialize(found, entity)?).map(Some)
    }
}

impl View for Snapshot<'_, '_> {
    fn latest(&mut self, entity: &str) -> Result<Option<Predecessor>> {
        let Some((facts, bytes)) = self.evidence(entity)? else {
            return Ok(None);
        };
        self.budget = self
            .budget
            .checked_sub(bytes)
            .ok_or(Error::Limit("guard validation exceeds 64 MiB"))?;
        Ok(Some(facts))
    }
    fn range(&mut self, start: &str, end: &str, remaining: &mut usize) -> Result<Vec<Predecessor>> {
        let mut names = self
            .session
            .candidates(&self.chain, start, end, None, *remaining + 1)?;
        for v in self.overlay() {
            if (start..end).contains(&v.entity.as_str()) {
                names.insert(v.entity.clone());
            }
        }
        *remaining = remaining
            .checked_sub(names.len())
            .ok_or(Error::Limit("range validation exceeds 1024 keys"))?;
        let mut values = vec![];
        for name in names {
            if let Some(v) = self.latest(&name)? {
                values.push(v);
            }
        }
        Ok(values)
    }
}

impl Engine {
    /// Plan on the actual selected files, then drop the session without publication.
    #[cfg(test)]
    pub(super) fn preview(&mut self, base: &Pin, request: &TransactionRequest) -> Result<Decision> {
        self.healthy()?;
        let mut s = Session::new(&mut self.disk, &self.head);
        Ok(s.submit(&[(base, request)])?.remove(0))
    }

    /// Fork a pinned cut, without copying any event body. Names are immutable.
    pub fn fork(&mut self, branch: &str, base: &Pin) -> Result<Pin> {
        id(branch)?;
        self.run(|s| {
            let parent = s.validate_pin(base)?;
            let key = catalog::named(b'B', branch);
            if branch == "main" || s.fetch::<Branch>(Index::State, &key)?.is_some() {
                return Err(Error::Invalid("branch exists"));
            }
            if parent.depth >= MAX_DEPTH {
                return Err(Error::Limit("branch ancestry limit"));
            }
            let child = Branch {
                parent: Some(base.clone()),
                through: base.sequence,
                depth: parent.depth + 1,
            };
            s.head.branches = add(s.head.branches, 1)?;
            s.apply(
                Index::State,
                &Changes::from([(key, serde_json::to_vec(&child)?)]),
            )?;
            Ok(Pin {
                store_id: base.store_id,
                branch: branch.to_owned(),
                sequence: base.sequence,
            })
        })
    }

    pub fn transact(&mut self, base: &Pin, request: &TransactionRequest) -> Result<Decision> {
        let mut answers = self.run(|s| s.submit(&[(base, request)]))?;
        Ok(answers.remove(0))
    }

    /// Up to eight submissions per atomic publication. A guarded conflict is
    /// itself a decision. An invalid request rejects the entire publication.
    pub fn transact_batch(&mut self, group: &[Submission]) -> Result<Vec<Decision>> {
        if !(1..=MAX_GROUP).contains(&group.len()) {
            return Err(Error::Limit("expected one to eight submissions"));
        }
        let input: Vec<_> = group.iter().map(|r| (&r.base, &r.request)).collect();
        self.run(|s| s.submit(&input))
    }
}

impl Session<'_> {
    fn publish_fresh(
        &mut self,
        fresh: &[Decision],
        #[cfg(test)] state: &mut Changes,
    ) -> Result<()> {
        #[cfg(test)]
        if fresh.len() == 3 && self.disk.skein.widths().len() > 1 {
            return self.stage_parts(fresh);
        }
        self.head.packs = add(self.head.packs, 1)?;
        #[cfg(test)]
        if self.head.eyelet.is_some() {
            let address = self.write_pack(fresh, Placement::Hot, Encoding::Json)?;
            return super::eyelet::bind(&self.head, fresh, &address, state);
        }
        self.write_pack(fresh, Placement::Hot, Encoding::Json)?;
        Ok(())
    }

    fn submit(&mut self, group: &[(&Pin, &TransactionRequest)]) -> Result<Vec<Decision>> {
        let mut fresh = Vec::<Decision>::new();
        let mut replies = Vec::with_capacity(group.len());
        let mut branches = BTreeMap::<String, Branch>::new();
        let mut requests = Changes::new();
        let mut state = Changes::new();
        let mut reply_size = 0;
        for &(base, req) in group {
            guard::validate(req)?;
            let current = self.validate_pin(base)?;
            let branch = branches.entry(base.branch.clone()).or_insert(current);
            let intent = disk::digest(&serde_json::to_vec(&(base, req))?);
            let prior = fresh
                .iter()
                .find(|d| d.branch == base.branch && d.outcome.request_id == req.request_id);
            let seen = if let Some(d) = prior {
                Some(d.clone())
            } else {
                self.by_name(&base.branch, &req.request_id)?
            };
            let row = if let Some(d) = seen {
                if d.intent != intent || d.outcome.base != Some(base.sequence) {
                    return Err(Error::RequestConflict);
                }
                d
            } else {
                let pin = Pin {
                    store_id: base.store_id,
                    branch: base.branch.clone(),
                    sequence: self.branch(&base.branch)?.through,
                };
                let chain = self.lineage(&pin)?;
                let mut snapshot = Snapshot {
                    session: self,
                    chain,
                    prior: &fresh,
                    budget: 64 << 20,
                };
                let cut = Cut {
                    store_id: base.store_id,
                    sequence: base.sequence,
                };
                let (outcome, events) = guard::decide(&mut snapshot, cut, branch.through, req)?;
                let position = add(self.head.positions, fresh.len() as u64 + 1)?;
                requests.insert(
                    catalog::request(&base.branch, &req.request_id),
                    serde_json::to_vec(&position)?,
                );
                if let Some(seq) = outcome.sequence {
                    branch.through = seq;
                    state.insert(
                        catalog::feed(&base.branch, seq),
                        serde_json::to_vec(&position)?,
                    );
                    for event in &events {
                        let key = catalog::event(&base.branch, &event.entity, seq);
                        let at = EventRef {
                            position,
                            ordinal: event.id.ordinal,
                            #[cfg(test)]
                            live_bytes: super::clasp::stamp(self.disk.clasp, event)?,
                        };
                        state.insert(key, serde_json::to_vec(&at)?);
                    }
                }
                let d = Decision {
                    branch: base.branch.clone(),
                    position,
                    intent,
                    events,
                    outcome,
                    conditions: req.conditions.clone(),
                };
                fresh.push(d.clone());
                d
            };
            reply_size += serde_json::to_vec(&row)?.len();
            if reply_size > super::MAX_REPLY {
                return Err(Error::Limit("group reply size"));
            }
            replies.push(row);
        }
        if fresh.is_empty() {
            return Ok(replies);
        }
        if serde_json::to_vec(&fresh)?.len() > MAX_PACK {
            return Err(Error::Limit("group exceeds pack limit"));
        }
        for row in &fresh {
            if row.outcome.sequence.is_some() {
                self.head.commits = add(self.head.commits, 1)?;
                self.head.events = add(self.head.events, row.events.len() as u64)?;
                let branch = &branches[&row.branch];
                if row.branch == "main" {
                    self.head.main = branch.through;
                } else {
                    state.insert(
                        catalog::named(b'B', &row.branch),
                        serde_json::to_vec(branch)?,
                    );
                }
            }
        }
        self.head.positions = add(self.head.positions, fresh.len() as u64)?;
        self.publish_fresh(
            &fresh,
            #[cfg(test)]
            &mut state,
        )?;
        self.apply(Index::Requests, &requests)?;
        self.apply(Index::State, &state)?;
        Ok(replies)
    }
}
