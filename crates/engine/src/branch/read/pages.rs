use super::{DECODE_LIMIT, Snapshot, TIMES, VERSIONS};
use crate::branch::{
    BranchAudit, BranchCut, BranchPage, BranchTransaction, BranchVersion, MAIN, write,
};
use crate::error::StorageResult;
use crate::types::{MAX_EXAMINED, validate_id};
use crate::{Cut, Error, MAX_FRAME_BYTES, PageLimits, Result, Store};
use serde::Serialize;

struct Page<T, C> {
    limits: PageLimits,
    bytes: usize,
    page: BranchPage<T, C>,
}

impl<T: Serialize, C> Page<T, C> {
    fn new(cut: &BranchCut, limits: PageLimits) -> Self {
        Self {
            limits,
            bytes: 0,
            page: BranchPage {
                cut: cut.clone(),
                items: Vec::new(),
                next: None,
                examined: 0,
                decoded_bytes: 0,
            },
        }
    }

    fn visit(&mut self) -> bool {
        if self.page.items.len() >= self.limits.rows
            || self.page.examined >= self.limits.examined
            || self.page.decoded_bytes > DECODE_LIMIT - MAX_FRAME_BYTES
        {
            return false;
        }
        self.page.examined += 1;
        true
    }

    fn push(&mut self, item: T) -> Result<bool> {
        let size = serde_json::to_vec(&item)
            .map_err(|_| Error::Corrupt("branch reply encoding"))?
            .len();
        if size > self.limits.bytes - self.bytes {
            if self.page.items.is_empty() {
                return Err(Error::Limit("first branch result exceeds byte budget"));
            }
            return Ok(false);
        }
        self.bytes += size;
        self.page.items.push(item);
        Ok(true)
    }

    fn more(mut self, cursor: C) -> BranchPage<T, C> {
        self.page.next = Some(cursor);
        self.page
    }
}

fn validate(cut: &BranchCut, after: u64, limits: PageLimits) -> Result<()> {
    limits.validate()?;
    if after > cut.sequence {
        return Err(Error::Invalid("cursor is beyond branch cut"));
    }
    Ok(())
}

impl Store {
    pub fn branch_feed(
        &self,
        cut: &BranchCut,
        after: u64,
        limits: PageLimits,
    ) -> Result<BranchPage<BranchTransaction, u64>> {
        validate(cut, after, limits)?;
        self.observe(|| {
            let view = Snapshot::at(self, cut)?;
            let mut result = Page::new(cut, limits);
            let mut seq = after;
            while seq < cut.sequence {
                if !result.visit() {
                    return Ok(result.more(seq));
                }
                let group = view.transaction(seq + 1, &mut result.page.decoded_bytes)?;
                if !result.push(group)? {
                    return Ok(result.more(seq));
                }
                seq += 1;
            }
            Ok(result.page)
        })
    }

    pub fn branch_history(
        &self,
        cut: &BranchCut,
        entity: &str,
        after: u64,
        limits: PageLimits,
    ) -> Result<BranchPage<BranchVersion, u64>> {
        validate_id(entity)?;
        validate(cut, after, limits)?;
        self.observe(|| {
            let view = Snapshot::at(self, cut)?;
            let mut result = Page::new(cut, limits);
            let mut seq = after;
            while let Some(id) = view.next_version(entity, seq)? {
                if !result.visit() {
                    return Ok(result.more(seq));
                }
                let version = view.version(id, entity, &mut result.page.decoded_bytes)?;
                if !result.push(view.label(version)?)? {
                    return Ok(result.more(seq));
                }
                seq = id.transaction;
            }
            Ok(result.page)
        })
    }

    pub fn branch_range(
        &self,
        cut: &BranchCut,
        after: Option<&str>,
        limits: PageLimits,
    ) -> Result<BranchPage<BranchVersion, String>> {
        if let Some(key) = after {
            validate_id(key)?;
        }
        limits.validate()?;
        self.observe(|| {
            let view = Snapshot::at(self, cut)?;
            let mut result = Page::new(cut, limits);
            let mut previous = after.map(str::to_owned);
            let mut resume = None;
            let mut hidden = 0;
            while let Some(entity) = view.next_key("", previous.as_deref())? {
                // Parent-only arrivals are not logical rows or safe continuation keys.
                let Some(id) = view.latest(&entity)? else {
                    hidden += 1;
                    if hidden > MAX_EXAMINED {
                        return Err(Error::Limit("branch range exceeds hidden key budget"));
                    }
                    previous = Some(entity);
                    continue;
                };
                if !result.visit() {
                    return Ok(result.more(resume.expect("one visible key visited")));
                }
                let version = view.version(id, &entity, &mut result.page.decoded_bytes)?;
                if !version.operation.is_deleted() && !result.push(view.label(version)?)? {
                    return Ok(result.more(resume.expect("nonempty page")));
                }
                resume = Some(entity.clone());
                previous = Some(entity);
            }
            Ok(result.page)
        })
    }

    pub fn branch_audit(
        &self,
        cut: &BranchCut,
        after: u64,
        limits: PageLimits,
    ) -> Result<BranchAudit> {
        let page = self.branch_feed(cut, after, limits)?;
        self.observe(|| {
            let view = Snapshot::at(self, cut)?;
            let mut audit = BranchAudit {
                cut: cut.clone(),
                after,
                transactions: page.items.len(),
                events: 0,
                logical_payload_bytes: 0,
                next: page.next,
                decoded_bytes: page.decoded_bytes,
            };
            let mut main_end = after;
            let mut last = None;
            for group in page.items {
                if last.is_some_and(|p| p >= group.order) {
                    return Err(Error::Corrupt("nonmonotonic branch order"));
                }
                last = Some(group.order);
                if group.origin == MAIN {
                    main_end = group.sequence;
                } else {
                    verify_local(&view, &group)?;
                }
                audit.events += group.events.len();
                for event in group.events {
                    audit.logical_payload_bytes +=
                        event.version.operation.payload().map_or(0, str::len) as u64;
                }
            }
            if main_end > after {
                let main = Cut {
                    store_id: cut.store_id,
                    sequence: main_end,
                };
                if self.audit_page(main, after, limits)?.next.is_some() {
                    return Err(Error::Corrupt("incomplete inherited audit"));
                }
            }
            Ok(audit)
        })
    }
}

fn verify_local(view: &Snapshot, group: &BranchTransaction) -> Result<()> {
    let owner = view.layer(group.sequence)?;
    let history = view.read.open_table(VERSIONS).storage()?;
    let times = view.read.open_table(TIMES).storage()?;
    for event in &group.events {
        let v = &event.version;
        let key = v.entity.as_str();
        let found = history.get((owner.serial, key, group.sequence)).storage()?;
        if found.map(|r| r.value()) != Some(v.id.ordinal) {
            return Err(Error::Corrupt("branch version index disagrees with frame"));
        }
        if let Some(t) = v.event_time
            && times
                .get((owner.serial, key, t, group.sequence))
                .storage()?
                .map(|r| r.value())
                != Some(v.id.ordinal)
        {
            return Err(Error::Corrupt("branch time index disagrees with frame"));
        }
        if view.next_version(key, v.predecessor.map_or(0, |id| id.transaction))? != Some(v.id) {
            return Err(Error::Corrupt(
                "branch predecessor chain disagrees with history",
            ));
        }
    }
    write::check_group(view, owner, group)
}
