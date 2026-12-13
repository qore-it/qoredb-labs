use super::*;
use crate::{Cut, PageLimits};

impl<T: Transport> Reader<'_, T> {
    pub(super) fn bounds(&self) -> Vec<(u32, u64, u64)> {
        let mut bounds = self
            .anchor
            .ancestors
            .iter()
            .map(|(&id, upper)| (id, upper.checkpoint, upper.through))
            .collect::<Vec<_>>();
        bounds.sort_by_key(|&(_, checkpoint, _)| checkpoint);
        bounds.push((
            self.view.branch,
            self.view.cut.checkpoint,
            self.view.cut.through,
        ));
        bounds
    }

    pub(super) fn exact(
        &mut self,
        key: u8,
        id: VersionId,
        head: VersionId,
    ) -> Result<Vec<Document>> {
        if id.transaction == 0 || id.transaction > head.transaction {
            return Ok(vec![]);
        }
        if let std::collections::btree_map::Entry::Vacant(entry) = self.cache.entry(id.transaction)
        {
            entry.insert(self.db.event(id.transaction)?);
        }
        let event = &self.cache[&id.transaction];
        if !self
            .anchor
            .includes(self.view, event.marker.branch, id.transaction)
            || event
                .documents
                .get(usize::from(id.ordinal))
                .is_none_or(|doc| doc.key != key)
        {
            return Ok(vec![]);
        }
        Ok(vec![self.load(key, id)?])
    }

    pub(super) fn history(
        &mut self,
        dir: Directory,
        q: &Query,
        binding: &str,
        resume: (u8, u64),
        limit: usize,
    ) -> Result<Page<Hit>> {
        let (from, after) = resume;
        if from < q.start || from >= q.end || after > self.view.cut.checkpoint {
            return Err(Error::Stale);
        }
        let bounds = self.bounds();
        let mut entries = Vec::new();
        'tiles: for (_, link) in dir.range((from / 8)..=((q.end - 1) / 8)) {
            let layers = self.db.layers(Some(link))?;
            for (&key, _) in layers.entries().range(from..q.end) {
                if self.db.policy.denied.contains(&key) || self.db.policy.erased.contains(&key) {
                    continue;
                }
                let mut cursor = if key == from { after } else { 0 };
                for &(branch, checkpoint, through) in &bounds {
                    if cursor >= checkpoint {
                        continue;
                    }
                    let field = version_key(branch, key);
                    let cut = Cut {
                        store_id: self.view.cut.domain,
                        sequence: checkpoint,
                    };
                    loop {
                        let budget = PageLimits {
                            rows: limit + 1 - entries.len(),
                            ..PageLimits::default()
                        };
                        self.db.publisher.work.lookups += 1;
                        let slice = self
                            .db
                            .publisher
                            .catalog
                            .history(cut, &field, cursor, budget)
                            .map_err(Fault::from)?;
                        for item in slice.items {
                            let id: VersionId = parse(item.operation.payload().ok_or(Error::Gap)?)?;
                            if id.transaction > through {
                                return Err(Error::Gap);
                            }
                            entries.push((key, item.id.transaction, branch, id));
                            if entries.len() > limit {
                                break 'tiles;
                            }
                        }
                        match slice.next {
                            None => break,
                            Some(next) if next > cursor => cursor = next,
                            _ => return Err(Error::Gap),
                        }
                    }
                }
            }
        }
        let next = if entries.len() > limit {
            entries.pop();
            let (key, checkpoint, _, _) = entries[limit - 1];
            Some(continuation(binding, checkpoint, Some(key))?)
        } else {
            None
        };
        let mut items = vec![];
        for (key, _, branch, id) in entries {
            let doc = self.load(key, id)?;
            if self.cache[&id.transaction].marker.branch != branch {
                return Err(Error::Gap);
            }
            items.push(Hit { doc, score: None });
        }
        Ok(Page {
            view: self.view.clone(),
            query: Some(q.clone()),
            items,
            next,
        })
    }
}
